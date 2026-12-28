//! Smart playlists: v0.4's saved views (`cinder_ui::views`, the rules, their words and their file
//! `/contents/cinder_views.conf`), shown as playlists. The songs are not stored: they are worked
//! out from the rules each time the list is built or its page is opened, so the list keeps itself
//! up to date. The rules are Added, Rating, Played, Format and Sort, as the live player has them.

use crate::backend::Snapshot;
use cinder_ui::model::PlaylistRow;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Kind, Row};
use cinder_ui::views::{self, SavedView};
use std::path::Path;
use std::sync::Arc;

pub const PATH: &str = "/contents/cinder_views.conf";

/// The views in the file; none when it is missing, as parsed (a bad line is skipped there).
pub fn load(path: &Path) -> Vec<SavedView> {
    read(path).unwrap_or_default()
}

fn read(path: &Path) -> std::io::Result<Vec<SavedView>> {
    match cinder_core::settings::read_text(&path.to_string_lossy()) {
        Ok(body) => Ok(views::parse(&body)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// The songs `v` holds, in its order, with the stars and plays as they are now.
pub fn tracks(s: &Snapshot, v: &SavedView, now: i64) -> Vec<i64> {
    let lib = &s.library;
    let found = v.tracks_with(lib, now, |id| s.stat(id));
    found.into_iter().map(|i| lib.songs[i].object_id).collect()
}

/// Put the smart playlists, and the row that makes a new one, among the playlists.
pub fn refresh(s: &mut Snapshot, all: &[SavedView]) {
    let now = crate::backend::now_unix();
    let mut rows: Vec<PlaylistRow> = s.playlists.iter().filter(|p| !p.smart).cloned().collect();
    rows.retain(|p| p.id != cinder_ui::lib5::NEW_LIST);
    rows.push(PlaylistRow {
        id: cinder_ui::lib5::NEW_LIST,
        ..Default::default()
    });
    rows.extend(all.iter().map(|v| {
        let ids = tracks(s, v, now);
        let track_list: Vec<_> = ids.iter().filter_map(|id| s.song(*id)).cloned().collect();
        PlaylistRow {
            id: v.id(),
            name: v.name.clone(),
            tracks: track_list.len() as u32,
            art: v.name.clone(),
            cover_album_id: track_list.first().map_or(0, |t| t.album_id),
            smart: true,
            rules: v.summary(),
            track_list,
            ..Default::default()
        }
    }));
    s.playlists = Arc::new(rows);
}

/// Keep `v` in the file: in place of the view `old` (by id) or as a new one. The file is read
/// again first, so a view a PC tool or v0.4 added since is kept. Gives the views now and the name
/// `v` ended up with (made unique). A file that cannot be read is left as it is.
pub fn save(
    path: &Path,
    mut v: SavedView,
    old: Option<i64>,
) -> std::io::Result<(Vec<SavedView>, String)> {
    let mut all = read(path)?;
    let at = old.and_then(|id| all.iter().position(|x| x.id() == id));
    if at.is_none() && all.len() >= views::MAX_VIEWS {
        return Err(std::io::Error::other("too many smart playlists"));
    }
    v.name = views::unique_name(&all, &views::clean_name(&v.name), at);
    match at {
        Some(i) => all[i] = v.clone(),
        None => all.push(v.clone()),
    }
    cinder_core::write_atomic(path, views::serialize(&all))?;
    Ok((all, v.name))
}

/// The rules page's state: the rules being set, the playlist they replace (none for a new one)
/// and how many songs they match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub view: SavedView,
    pub old: Option<i64>,
    pub n: usize,
}

impl Draft {
    /// The page for view `id`, or for a new one when it is not there.
    pub fn open(s: &Snapshot, id: Option<i64>) -> Draft {
        let all = load(Path::new(PATH));
        let view = id.and_then(|id| all.into_iter().find(|v| v.id() == id));
        let old = view.as_ref().map(SavedView::id);
        let mut d = Draft {
            view: view.unwrap_or_default(),
            old,
            n: 0,
        };
        d.count(s);
        d
    }

    pub fn count(&mut self, s: &Snapshot) {
        self.n = tracks(s, &self.view, crate::backend::now_unix()).len();
    }
}

/// What a row of the rules page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    None,
    Added,
    Rating,
    Played,
    Format,
    Sort,
    Name,
    Play,
    Save,
}

pub fn title() -> &'static str {
    cinder_ui::i18n::text("Smart playlist")
}

/// The page as live draws it: how many songs match, a pick for each rule, then Name, Play, Save.
pub fn rows(d: &Draft) -> (Vec<Row>, Vec<Do>) {
    use cinder_ui::views::{Added, FormatRule, Played, ViewSort, RATINGS, RATING_LABELS};
    let text = cinder_ui::i18n::text;
    let v = &d.view;
    let pick = |label: &str, words: &[&str], at: Option<usize>| Row {
        label: text(label).into(),
        sub: String::new(),
        kind: Kind::Pick(
            words.iter().map(|w| text(w).to_string()).collect(),
            at.unwrap_or(0),
        ),
    };
    let row = |label: &str, sub: &str, kind| Row {
        label: text(label).into(),
        sub: text(sub).into(),
        kind,
    };
    let mut out = vec![(
        Row {
            label: match d.n {
                1 => text("1 song matches").into(),
                n => cinder_ui::ui_format!("{n} songs match", n = n),
            },
            sub: text("It keeps itself up to date").into(),
            kind: Kind::Hero(cinder_ui::set5::Glyph::Rules),
        },
        Do::None,
    )];
    out.extend([
        (
            pick(
                "Added",
                &Added::words(),
                Added::ALL.iter().position(|a| *a == v.added),
            ),
            Do::Added,
        ),
        (
            pick(
                "Rating",
                &RATING_LABELS,
                RATINGS.iter().position(|r| *r == v.min_rating),
            ),
            Do::Rating,
        ),
        (
            pick(
                "Played",
                &Played::words(),
                Played::ALL.iter().position(|a| *a == v.played),
            ),
            Do::Played,
        ),
        (
            pick(
                "Format",
                &FormatRule::LABELS,
                FormatRule::ALL.iter().position(|a| *a == v.format),
            ),
            Do::Format,
        ),
        (
            pick(
                "Sort",
                &ViewSort::LABELS,
                ViewSort::ALL.iter().position(|a| *a == v.sort),
            ),
            Do::Sort,
        ),
    ]);
    // A new list is named here; one that exists keeps its name.
    if d.old.is_none() {
        let name = if v.name.is_empty() {
            text("Smart playlist")
        } else {
            &v.name
        };
        out.push((row("Name", "", Kind::Nav(name.to_string())), Do::Name));
    }
    out.push((row("Play", "", Kind::Button(Chip::On)), Do::Play));
    out.push((row("Save", "", Kind::Button(Chip::Off)), Do::Save));
    out.into_iter().unzip()
}

/// Option `k` of the pick `what` was tapped.
pub fn choose(d: &mut Draft, what: Do, k: usize) {
    use cinder_ui::views::{Added, FormatRule, Played, ViewSort, RATINGS};
    let v = &mut d.view;
    match what {
        Do::Added => v.added = Added::ALL[k.min(4)],
        Do::Rating => v.min_rating = RATINGS[k.min(4)],
        Do::Played => v.played = Played::ALL[k.min(3)],
        Do::Format => v.format = FormatRule::ALL[k.min(4)],
        Do::Sort => v.sort = ViewSort::ALL[k.min(4)],
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_ui::model::{SongRow, TrackStat};
    use cinder_ui::views::{Added, Played};

    /// A library of four songs: new and loved, new and unrated, old and played, old.
    fn sample() -> Snapshot {
        let now = crate::backend::now_unix();
        let day = 86_400;
        let song = |id: i64, title: &str, days: i64| SongRow {
            title: title.into(),
            object_id: id,
            added: now - days * day,
            ..Default::default()
        };
        let mut lib = cinder_ui::Library {
            songs: vec![
                song(1, "Fresh", 3),
                song(2, "Newer", 10),
                song(3, "Old", 200),
                song(4, "Older", 400),
            ],
            ..Default::default()
        };
        let st = |rating, plays| TrackStat {
            rating,
            plays,
            last_played: if plays > 0 { now - day } else { 0 },
        };
        lib.stats.insert(1, st(5, 12));
        lib.stats.insert(3, st(3, 2));
        let files = crate::backend::Files {
            song: crate::backend::rows_of(&lib),
            ..Default::default()
        };
        Snapshot {
            library: Arc::new(lib),
            files: Arc::new(files),
            ..Default::default()
        }
    }

    fn view(name: &str, f: impl Fn(&mut SavedView)) -> SavedView {
        let mut v = SavedView::new(name);
        f(&mut v);
        v
    }

    /// The rules pick the songs, a play counted since the build is seen, and the page's rows say
    /// so in words.
    #[test]
    fn rules_pick_songs_and_rows_follow_them() {
        let mut s = sample();
        let month = view("New", |v| v.added = Added::Month);
        let ids = |s: &Snapshot, v: &SavedView| tracks(s, v, crate::backend::now_unix());
        assert_eq!(ids(&s, &month).len(), 2);
        let loved = view("Loved", |v| v.min_rating = 4);
        assert_eq!(ids(&s, &loved), [1]);
        let never = view("Never", |v| v.played = Played::Never);
        assert_eq!(ids(&s, &never), [2, 4]);
        // Song 4 gets rated after the library was built.
        let st = TrackStat {
            rating: 5,
            ..Default::default()
        };
        Arc::make_mut(&mut s.rated).insert(4, st);
        assert_eq!(ids(&s, &loved), [1, 4]);
        refresh(&mut s, &[month, loved]);
        let rows: Vec<_> = s.playlists.iter().map(|p| (p.smart, p.tracks)).collect();
        assert_eq!(rows, [(false, 0), (true, 2), (true, 2)]);
        assert_eq!(s.playlists[1].rules, "Added in the last 30 days");
        // A second refresh does not pile rows up.
        refresh(&mut s, &[]);
        assert_eq!(s.playlists.len(), 1);
    }

    /// The rules page counts what matches, and a pick changes the rules.
    #[test]
    fn the_rules_page_counts_and_picks() {
        let s = sample();
        let mut d = Draft::default();
        d.count(&s);
        assert_eq!(d.n, 4);
        let (shown, acts) = rows(&d);
        assert_eq!(shown[0].label, "4 songs match");
        assert_eq!(acts.last(), Some(&Do::Save));
        assert!(acts.contains(&Do::Name));
        choose(&mut d, Do::Added, 2);
        d.count(&s);
        assert_eq!(
            (d.n, d.view.summary().as_str()),
            (2, "Added in the last 30 days")
        );
        let (shown, _) = rows(&d);
        assert_eq!(
            shown[1].kind,
            Kind::Pick(
                cinder_ui::views::Added::LABELS.map(String::from).to_vec(),
                2
            )
        );
        d.old = Some(1);
        assert!(!rows(&d).1.contains(&Do::Name));
    }

    /// A smart playlist is saved into the file, kept beside the others, and the file reads back.
    #[test]
    fn a_smart_playlist_is_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("app5-smart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cinder_views.conf");
        // One that v0.4 made, with a key this build does not know: it is kept.
        std::fs::write(&path, "[Old]\nrating=3\nfuture=1\n").unwrap();
        let v = view("Fresh", |v| {
            (v.added, v.min_rating, v.played) = (Added::Week, 4, Played::Recent);
        });
        let (all, name) = save(&path, v.clone(), None).unwrap();
        assert_eq!((all.len(), name.as_str()), (2, "Fresh"));
        assert_eq!(load(&path), all);
        assert_eq!(all[1], v);
        // The same name again is made unique; an edit by id keeps the place.
        assert_eq!(save(&path, v.clone(), None).unwrap().1, "Fresh 2");
        let edit = view("Fresh", |v| v.min_rating = 5);
        let (all, _) = save(&path, edit, Some(v.id())).unwrap();
        assert_eq!((all.len(), all[1].min_rating), (3, 5));
        // Bad values are Any, not an error.
        std::fs::write(&path, "[Odd]\nadded=soon\nrating=x\nsort=?\n").unwrap();
        assert_eq!(load(&path), [SavedView::new("Odd")]);
        // A name typed on Windows, in its own letters, is not spoilt by the next save.
        std::fs::write(&path, b"[Caf\xE9]\n").unwrap();
        assert_eq!(save(&path, v, None).unwrap().0[0].name, "Caf\u{e9}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A read that failed is not an empty file: saving one playlist must not drop the others.
    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let dir = std::env::temp_dir().join(format!("app5-smart-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("views.conf");
        let view = |name: &str| SavedView {
            name: name.into(),
            ..Default::default()
        };
        assert_eq!(save(&file, view("One"), None).unwrap().0.len(), 1);
        use std::os::unix::fs::PermissionsExt;
        let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o000);
        if std::fs::read(&file).is_err() {
            assert!(save(&file, view("Two"), None).is_err());
        }
        mode(0o644);
        assert_eq!(load(&file).len(), 1, "One is still there");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
