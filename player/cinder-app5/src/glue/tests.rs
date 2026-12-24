use super::*;
use crate::queue::Queue;
use cinder_ui::model::SongRow;
use cinder_ui::shuffle::ShuffleBy;

fn album(name: &str) -> Place {
    Place::Album(1, name.into())
}

#[test]
fn a_song_follows_one_song_and_chains_never_close() {
    let mut l = Links::default();
    assert_eq!(l.add(Scope::Everywhere, "a", "b"), Ok(()));
    assert_eq!(
        l.add(Scope::Everywhere, "a", "b"),
        Ok(()),
        "again is no change"
    );
    assert_eq!(l.0.len(), 1);
    assert_eq!(l.add(Scope::Everywhere, "a", "a"), Err(Refusal::Itself));
    assert_eq!(
        l.add(Scope::Everywhere, "a", "c"),
        Err(Refusal::Taken),
        "two after one"
    );
    assert_eq!(
        l.add(Scope::Everywhere, "c", "b"),
        Err(Refusal::Taken),
        "two before one"
    );
    assert_eq!(l.add(Scope::Everywhere, "b", "c"), Ok(()));
    assert_eq!(l.add(Scope::Everywhere, "c", "a"), Err(Refusal::Circle));
    // A scoped join meets the Everywhere ones in the same list.
    assert_eq!(
        l.add(Scope::Album("X".into()), "a", "z"),
        Err(Refusal::Taken)
    );
    assert_eq!(
        l.add(Scope::Album("X".into()), "c", "a"),
        Err(Refusal::Circle)
    );
    assert_eq!(l.add(Scope::Album("X".into()), "y", "z"), Ok(()));
    // Another album's joins are a different list.
    assert_eq!(l.add(Scope::Album("Y".into()), "q", "z"), Ok(()));
    assert_eq!(
        l.add(Scope::Playlist(3), "p", "q"),
        Err(Refusal::Unkeepable)
    );
    assert_eq!(
        l.add(Scope::Everywhere, "t\tab", "q"),
        Err(Refusal::Unkeepable)
    );
}

#[test]
fn joins_survive_a_relaunch_and_a_rescan() {
    let mut l = Links::default();
    l.add(Scope::Everywhere, "/m/a.flac", "/m/b.flac").unwrap();
    l.add(Scope::Album("Pink Moon".into()), "/m/c.flac", "/m/d.flac")
        .unwrap();
    l.add(Scope::Artist("Nick".into()), "/m/e.flac", "/m/f.flac")
        .unwrap();
    let dir = std::env::temp_dir().join(format!("glue5-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("glue5.conf");
    cinder_core::write_atomic(&path, l.encode().as_bytes()).unwrap();
    let back = Links::parse(&std::fs::read_to_string(&path).unwrap());
    assert_eq!(back, l);
    // A line that does not read costs only itself.
    let rough = format!("{}junk\nx\ty\n", l.encode());
    assert_eq!(Links::parse(&rough), l);
    // A rescan renumbers the songs; the paths are what the joins know.
    let first = back.in_library(|p| Some(p.len() as i64 + p.as_bytes()[3] as i64));
    let second = back.in_library(|p| Some(1000 + p.as_bytes()[3] as i64));
    assert_eq!(first.len(), 3);
    assert_ne!(first[0].from, second[0].from);
    assert_eq!(second[0].to - second[0].from, 1);
    // A deleted file's joins do not apply, and come back with the file.
    let gone = back.in_library(|p| (p != "/m/b.flac").then_some(1));
    assert_eq!(gone.len(), 2);
    assert_eq!(back.in_library(|_| Some(1)).len(), 3);
    let mut l2 = back.clone();
    l2.forget("/m/b.flac");
    assert_eq!(l2.0.len(), 2, "forgotten on purpose");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn joins_are_made_and_unlinked() {
    let _one = crate::settings::fresh();
    reset();
    // No settings folder here: joins live in memory and nothing is written.
    assert_eq!(link(Scope::Everywhere, "/a", "/b"), Ok(()));
    assert_eq!(link(Scope::Everywhere, "/b", "/a"), Err(Refusal::Circle));
    let ids = |p: &str| Some(p.len() as i64 + p.as_bytes()[1] as i64);
    assert_eq!(
        holding(&links().in_library(ids), Some(&album("X"))).len(),
        1
    );
    assert_eq!(unlink(&Scope::Everywhere, "/a"), Ok(true));
    assert_eq!(unlink(&Scope::Everywhere, "/a"), Ok(false));
    assert!(links().0.is_empty());
    reset();
}

/// A file that is there and cannot be read is not an empty one, and one a computer put back is read.
#[test]
fn a_file_that_cannot_be_read_is_not_written_over() {
    let _one = crate::settings::fresh();
    reset();
    let dir = std::env::temp_dir().join(format!("glue5-unread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("glue5.conf");
    std::fs::create_dir_all(&path).unwrap(); // a read of it fails, though not with "no such file"
    std::fs::write(dir.join("cinder_settings.conf"), "").unwrap();
    let conf = std::ffi::CString::new(dir.join("cinder_settings.conf").to_str().unwrap()).unwrap();
    unsafe { crate::settings::cinder_settings_load(conf.as_ptr()) };
    assert!(links().0.is_empty());
    assert_eq!(link(Scope::Everywhere, "/a", "/b"), Err(Refusal::Unread));
    assert_eq!(unlink(&Scope::Everywhere, "/a"), Err(Refusal::Unread));
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, "e\t/m/1.flac\t/m/2.flac\n").unwrap();
    assert_eq!(link(Scope::Everywhere, "/a", "/b"), Ok(()));
    assert_eq!(links().0.len(), 2, "the old one is still there");
    let written = || {
        Links::parse(&std::fs::read_to_string(&path).unwrap())
            .0
            .len()
    };
    let end = Instant::now() + std::time::Duration::from_secs(10);
    while written() != 2 && Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(written(), 2, "the backend writes it");
    // A backup put back over USB.
    std::fs::write(&path, "e\t/m/1.flac\t/m/2.flac\n").unwrap();
    assert_eq!(links().0.len(), 2, "not read on every draw");
    reread();
    assert_eq!(links().0.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
    reset();
}

#[test]
fn scopes_hold_only_in_their_own_list() {
    let links = [
        Link {
            scope: Scope::Everywhere,
            from: 1,
            to: 2,
        },
        Link {
            scope: Scope::Album("X".into()),
            from: 3,
            to: 4,
        },
        Link {
            scope: Scope::Artist("A".into()),
            from: 5,
            to: 6,
        },
        Link {
            scope: Scope::Playlist(7),
            from: 8,
            to: 9,
        },
    ];
    assert_eq!(holding(&links, None).len(), 1);
    assert_eq!(holding(&links, Some(&album("X"))).len(), 2);
    assert_eq!(holding(&links, Some(&album("Y"))).len(), 1);
    assert_eq!(holding(&links, Some(&Place::Artist("A".into()))).len(), 2);
    assert_eq!(
        holding(&links, Some(&Place::Playlist(7, "P".into()))).len(),
        2
    );
    // Two followers of one song, or two songs before one: the first wins.
    let clash = [
        Link {
            scope: Scope::Everywhere,
            from: 1,
            to: 2,
        },
        Link {
            scope: Scope::Album("X".into()),
            from: 1,
            to: 3,
        },
        Link {
            scope: Scope::Album("X".into()),
            from: 4,
            to: 2,
        },
    ];
    assert_eq!(holding(&clash, Some(&album("X"))).len(), 1);
}

#[test]
fn runs_gather_joined_songs_in_order() {
    let pairs: HashMap<i64, i64> = [(5, 2), (2, 9), (7, 7 + 100)].into();
    let ids = [1, 2, 3, 5, 9, 7];
    let (at, glue) = runs(&pairs, &ids);
    let got: Vec<i64> = at.iter().map(|&i| ids[i]).collect();
    assert_eq!(got, [1, 3, 5, 2, 9, 7], "5, 2, 9 together, where 5 stood");
    assert_eq!(glue, [false, false, false, true, true, false]);
    // A circle is left alone, a song listed twice joins at its first place.
    let ring: HashMap<i64, i64> = [(1, 2), (2, 1)].into();
    let (at, glue) = runs(&ring, &[1, 2, 3]);
    assert_eq!(at.len(), 3);
    assert!(glue.iter().filter(|g| **g).count() <= 1);
    let twice: HashMap<i64, i64> = [(1, 2)].into();
    let (at, _) = runs(&twice, &[1, 3, 1, 2]);
    let mut sorted = at.clone();
    sorted.sort();
    assert_eq!(sorted, [0, 1, 2, 3], "every row once");
}

fn songs(n: i64) -> Vec<SongRow> {
    (1..=n)
        .map(|id| SongRow {
            object_id: id,
            album_id: (id - 1) / 3 + 1,
            artist: format!("A{}", (id - 1) / 3 + 1),
            track: ((id - 1) % 3) as i32,
            disc: 1,
            ..Default::default()
        })
        .collect()
}

/// Every way of shuffling keeps joined songs together and in order, even when the join crosses
/// albums; with nothing joined a shuffle is what it was.
#[test]
fn every_shuffle_mode_keeps_runs() {
    let rows = songs(12);
    let links = vec![
        Link {
            scope: Scope::Everywhere,
            from: 2,
            to: 9,
        },
        Link {
            scope: Scope::Everywhere,
            from: 9,
            to: 4,
        },
        Link {
            scope: Scope::Album("X".into()),
            from: 11,
            to: 12,
        },
    ];
    for by in ShuffleBy::ALL {
        for _ in 0..30 {
            let mut q = Queue::default();
            q.by = by;
            q.set_links(links.clone());
            q.sync_keys(&rows);
            let mut ids: Vec<i64> = (1..=12).collect();
            q.deal_ids(&mut ids, None);
            let at = ids.iter().position(|i| *i == 2).unwrap();
            assert_eq!(ids[at..at + 3], [2, 9, 4], "{by:?} {ids:?}");
            assert_eq!(ids.len(), 12);
            // The album-scoped join holds in that album's list only.
            let mut ids: Vec<i64> = (1..=12).collect();
            q.deal_ids(&mut ids, Some(&album("X")));
            let at = ids.iter().position(|i| *i == 11).unwrap();
            assert_eq!(ids[at + 1], 12, "{by:?} {ids:?}");
            // The Shuffle button on a playing queue.
            let mut q2 = Queue::default();
            q2.by = by;
            q2.set_links(links.clone());
            q2.sync_keys(&rows);
            q2.list = (1..=12).collect();
            q2.idx = 5;
            q2.toggle_shuffle();
            let at = q2.list.iter().position(|i| *i == 2).unwrap();
            if q2.list.contains(&9) && at + 2 < q2.list.len() && q2.list[at + 1] == 9 {
                assert_eq!(q2.list[at + 2], 4, "{by:?} {:?}", q2.list);
            }
        }
    }
}

/// Up Next's Mix keeps a run whole and in order, and a song kept with the playing one stays next.
#[test]
fn mix_keeps_runs() {
    let link = |from, to| Link {
        scope: Scope::Everywhere,
        from,
        to,
    };
    for _ in 0..30 {
        let mut q = Queue::default();
        q.set_links(vec![link(7, 8), link(8, 9), link(1, 2)]);
        q.list = (1..=12).collect();
        assert!(q.mix());
        assert_eq!(
            q.list[..2],
            [1, 2],
            "the playing song's partner stays next: {:?}",
            q.list
        );
        let at = q.list.iter().position(|i| *i == 7).unwrap();
        assert_eq!(q.list[at..at + 3], [7, 8, 9], "{:?}", q.list);
        let mut sorted = q.list.clone();
        sorted.sort();
        assert_eq!(sorted, (1..=12).collect::<Vec<i64>>());
    }
}
