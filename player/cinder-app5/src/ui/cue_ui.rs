//! A tap on a CUE track of an album page (`cue_tracks.rs`).

use super::*;

impl Ui {
    /// Play CUE track `n` of the album page: its file, from the track's start. The file already
    /// playing is only seeked: a tap on the playing song leaves Up Next alone.
    pub(super) fn play_cue(&mut self, n: usize) -> i32 {
        let Some(Kind::Album(id, name)) = self.page.kind().cloned() else {
            return ACT_NONE;
        };
        let snap = self.snap.clone();
        let Some(c) = pages::find_album(&snap, id, &name).and_then(|a| {
            let c = a.cue.get(n)?;
            Some((a.track_list.get(c.file)?.object_id, c.start_ms))
        }) else {
            return ACT_NONE;
        };
        let (file, ms) = c;
        let ms = ms.clamp(0, i32::MAX as i64) as i32;
        if snap.now_id == Some(file) {
            self.lyric_seek = Some(ms);
            return ACT_LYRIC_SEEK;
        }
        let songs = self.page.songs.clone();
        let at = songs.iter().position(|s| *s == file).unwrap_or(0);
        let act = self.play(&songs, at);
        // The seek lands once the list is playing: a started list takes it.
        if act == ACT_PLAY_INDEX {
            self.q().start_at(ms);
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::Tap;
    use cinder_ui::model::CueRow;

    /// The sample library's first album as one file with a three-track sheet, known to the player.
    fn snap() -> (Arc<Snapshot>, Kind) {
        let mut lib = cinder_ui::Library::sample();
        let a = &mut lib.album_groups[0].albums[0];
        a.track_list.truncate(1);
        let line = |title: &str, start_ms| CueRow {
            file: 0,
            title: title.into(),
            start_ms,
            dur: "1:00".into(),
        };
        a.cue = vec![line("A", 0), line("B", 60_000), line("C", 120_000)];
        let id = a.track_list[0].object_id;
        let kind = Kind::Album(a.album_id, a.name.clone());
        let mut files = crate::backend::Files::default();
        files.path.insert(id, "/music/a.flac".into());
        files.id.insert("/music/a.flac".into(), id);
        let s = Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Snapshot::default()
        };
        (Arc::new(s), kind)
    }

    #[test]
    fn a_cue_track_plays_its_file_from_the_tracks_start() {
        let _turn = crate::settings::fresh();
        let (s, kind) = snap();
        let mut u = Ui::new(None, Default::default());
        u.snap = s.clone();
        u.page.update(&kind, &s);
        let n = u.page.taps.iter().position(|t| *t == Tap::Cue(1)).unwrap();
        assert!(matches!(u.page.items[n], Item::Row { num: 2, .. }));
        assert_eq!(u.tap_book_line(&kind, n, false), ACT_PLAY_INDEX);
        assert_eq!(u.q().take_seek(), 60_000);
        // The file already playing is seeked, not started again.
        let id = s.library.albums_flat()[0].track_list[0].object_id;
        u.snap = Arc::new(Snapshot {
            now_id: Some(id),
            ..(*s).clone()
        });
        assert_eq!(u.play_cue(2), ACT_LYRIC_SEEK);
        assert_eq!(u.scrub_end(), 120_000);
    }
}
