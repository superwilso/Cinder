//! The Winamp skin or cassette tape the theme in force wears (`art.from`): which one, read on the
//! backend thread (`backend::run`) and held until the answer changes.
//!
//! A pick belongs to one theme: `v5_art = <theme id>/<file or folder name>`, and another theme has
//! its own pictures. v0.4's `wsz=` / `tape=` (unset or gone: the first by name, as in v0.4) count
//! only while no theme has been chosen in v0.5 (`v5_theme` unset). A `cassette.txt` beside the song
//! names the tape and the reel over either. A name that is not on the drive is the theme's own
//! pictures.

use crate::backend::Snapshot;
use crate::settings;
use cinder_core::art_drive::{self, Kind};
use cinder_ui::look::import::Import;
use cinder_ui::scene::sheets::ArtFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const KEY: &str = "v5_art";

static NOW: Mutex<Option<Arc<Import>>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);
/// The names on the drive, and which of them is worn.
static NAMES: Mutex<(Vec<String>, Option<usize>)> = Mutex::new((Vec::new(), None));

/// The one picked is damaged or does not fit the theme.
static BAD: AtomicBool = AtomicBool::new(false);

/// The one picked cannot be worn, so the theme's own pictures are shown: the Look page says so.
pub fn bad() -> bool {
    BAD.load(Ordering::SeqCst)
}

/// True when that is news.
pub fn set_bad(is: bool) -> bool {
    BAD.swap(is, Ordering::SeqCst) != is
}

/// The skin or tape in force; None for the theme's own pictures.
pub fn chosen() -> Option<Arc<Import>> {
    NOW.lock().unwrap().clone()
}

/// Bumped whenever [`chosen`] answers something else.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

/// The skins or tapes on the drive as of the last look, and which one is worn: for the Look page,
/// which must not read the drive itself.
pub fn names() -> (Vec<String>, Option<usize>) {
    NAMES.lock().unwrap().clone()
}

/// The listener chose `name` for `theme` (None: its own pictures). The write is for the backend.
#[must_use = "the write goes to the backend"]
pub fn pick(theme: &str, name: Option<&str>) -> Option<settings::Save> {
    let value = name.map_or_else(String::new, |n| format!("{theme}/{n}"));
    let mut lines = vec![(KEY.to_string(), value)];
    // A pick is a v0.5 choice, or v0.4's first by name would come back over "own pictures".
    if settings::get("v5_theme").unwrap_or_default().is_empty() {
        lines.push(("v5_theme".into(), crate::prefs::day_theme_id()));
    }
    settings::put(lines, Vec::new())
}

/// A theme that takes pictures from the drive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Want {
    kind: Kind,
    theme: String,
}

impl Want {
    pub fn is_wsz(&self) -> bool {
        self.kind == Kind::Wsz
    }
}

/// `art_from`: the theme's `art.from` word.
pub fn wants(theme: &str, art_from: &str) -> Option<Want> {
    let kind = match art_from {
        "wsz" => Kind::Wsz,
        "tape" => Kind::Tape,
        _ => return None,
    };
    let theme = theme.to_string();
    Some(Want { kind, theme })
}

/// What the theme in force takes from the drive.
pub fn wanted(s: &Snapshot) -> Option<Want> {
    let theme = s.looks.theme(&crate::prefs::theme_id())?;
    wants(&theme.id, ArtFrom::WORDS[theme.art_from as usize])
}

/// Which name the settings ask for.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Pick {
    /// `v5_art`'s, for this theme.
    Named(String),
    /// v0.4's key; its first by name when that is not there.
    V4(String),
    Own,
}

impl Pick {
    fn of(want: &Want) -> Pick {
        let v5 = settings::get(KEY).unwrap_or_default();
        if let Some((_, name)) = v5.split_once('/').filter(|(id, _)| *id == want.theme) {
            return Pick::Named(name.to_string());
        }
        // A theme on trial, or Night's own, was chosen in v0.5: only the one `style=` gives is
        // v0.4's.
        let from_v4 = settings::get("v5_theme").unwrap_or_default().is_empty()
            && want.theme == crate::prefs::day_theme_id();
        if !from_v4 {
            return Pick::Own;
        }
        let key = match want.kind {
            Kind::Wsz => "wsz",
            Kind::Tape => "tape",
        };
        Pick::V4(settings::get(key).unwrap_or_default())
    }

    fn among<'a>(&self, all: &'a [String]) -> Option<&'a String> {
        match self {
            Pick::Named(n) => all.iter().find(|a| *a == n),
            Pick::V4(n) => all.iter().find(|a| *a == n).or(all.first()),
            Pick::Own => None,
        }
    }
}

/// What was last asked and read, so nothing is read twice.
#[derive(Default)]
pub struct Follow {
    /// The kind, the pick, and the playing song's folder (tapes: its `cassette.txt`).
    asked: Option<(Kind, Pick, PathBuf)>,
    /// The kind, the name and the reel that were read.
    read: Option<(Kind, String, Option<String>)>,
    /// The files may have changed under the same names.
    stale: bool,
}

impl Follow {
    /// Read what is now wanted, for the song at `uri`; true when [`chosen`] or [`names`] changed.
    pub fn follow(&mut self, contents: &Path, want: Option<Want>, uri: &str) -> bool {
        let Some(want) = want else {
            // No theme asks: the pictures are let go.
            let had = self.asked.take().is_some() | self.read.take().is_some();
            if had {
                *NAMES.lock().unwrap() = Default::default();
            }
            return had && (put(None) | set_bad(false));
        };
        let (kind, pick) = (want.kind, Pick::of(&want));
        let song = (kind == Kind::Tape && uri.starts_with('/')).then_some(uri);
        let folder = song.and_then(|u| Path::new(u).parent());
        let asked = Some((
            kind,
            pick.clone(),
            folder.map_or_else(Default::default, Into::into),
        ));
        if asked == self.asked {
            return false;
        }
        self.asked = asked;
        let (tape, reel) = song.map_or((None, None), art_drive::folder_choice);
        let all = art_drive::list_in(contents, kind);
        let name = tape.or_else(|| pick.among(&all).cloned());
        let listed = {
            let worn = name.as_ref().and_then(|n| all.iter().position(|a| a == n));
            let new = (all, worn);
            let mut now = NAMES.lock().unwrap();
            let changed = *now != new;
            *now = new;
            changed
        };
        let read = name.map(|n| (kind, n, reel));
        if !std::mem::take(&mut self.stale) && read.is_some() && read == self.read {
            return listed;
        }
        let art = read.as_ref().and_then(|(kind, name, reel)| {
            art_drive::read_in(contents, *kind, name, reel.as_deref())
                .map_err(|e| eprintln!("cinder-app5: {e}"))
                .ok()
        });
        let bad = set_bad(read.is_some() && art.is_none());
        self.read = read;
        put(art.map(Arc::new)) | listed | bad
    }

    /// The library is opening or open: after a computer had the drive (`reopen`) the files may be
    /// others, and at a start the drive may not have been there yet.
    pub fn look_again(&mut self, reopen: bool) {
        if reopen || chosen().is_none() {
            (self.asked, self.stale) = (None, true);
        }
    }
}

fn put(art: Option<Arc<Import>>) -> bool {
    let mut now = NOW.lock().unwrap();
    if *now == art {
        return false;
    }
    *now = art;
    REV.fetch_add(1, Ordering::SeqCst);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    /// A tape folder whose picture is one grey 2×2 BMP.
    fn tape(drive: &Path, name: &str, grey: u8) {
        let mut b = b"BM".to_vec();
        for v in [70u32, 0, 54, 40, 2, 2] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[1, 0, 24, 0]);
        b.resize(54, 0);
        b.resize(70, grey);
        let dir = drive.join("cinder_cassette/tape").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.bmp"), b).unwrap();
    }

    fn grey() -> Option<u32> {
        chosen().map(|i| i.sheets[0].1.px[0] & 0xff)
    }

    /// One test: what is chosen is one value for the whole process.
    #[test]
    fn a_pick_is_its_theme_s_and_v04_s_keys_count_only_before_v05() {
        let _turn = settings::fresh();
        let d = std::env::temp_dir().join(format!("app5-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        tape(&d, "a", 10);
        tape(&d, "b", 20);
        std::fs::create_dir_all(d.join("music/own")).unwrap();
        std::fs::write(d.join("music/own/cassette.txt"), "tape: a\n").unwrap();
        let at = |p: &str| d.join(p).to_string_lossy().into_owned();
        let (song, own_song) = (at("music/1.flac"), at("music/own/1.flac"));
        let set = settings::keep;
        let mut f = Follow::default();
        let on = |theme: &str| wants(theme, "tape");
        assert_eq!(wants("x", "none"), None);

        // v0.4's settings, no theme chosen in v0.5: unset is the first by name, else the named one.
        // `style=nocturne` is where the theme in force comes from.
        set("style", "nocturne");
        assert!(f.follow(&d, on("nocturne"), &song));
        assert_eq!(grey(), Some(10));
        assert_eq!(names(), (vec!["a".into(), "b".into()], Some(0)));
        let first = rev();
        set("tape", "b");
        assert!(f.follow(&d, on("nocturne"), &song));
        assert_eq!((grey(), rev()), (Some(20), first + 1));
        assert!(!f.follow(&d, on("nocturne"), &song));
        set("tape", "gone");
        assert!(f.follow(&d, on("nocturne"), &song));
        assert_eq!(grey(), Some(10), "v0.4's is gone: the first");
        // Another theme than `style=` gives (on trial, Night's own) takes none of them.
        assert!(f.follow(&d, on("other"), &song));
        assert_eq!(grey(), None);

        // A theme chosen in v0.5 never takes a file by itself, v0.4's keys still there.
        set("v5_theme", "a-theme");
        set("tape", "b");
        assert!(!f.follow(&d, on("a-theme"), &song));
        assert_eq!(grey(), None);

        // Picked on A, then B, then A again.
        drop(pick("a-theme", Some("b")));
        assert!(f.follow(&d, on("a-theme"), &song));
        assert_eq!(grey(), Some(20));
        assert!(f.follow(&d, on("b-theme"), &song));
        assert_eq!(grey(), None, "B shows its own");
        assert!(f.follow(&d, on("a-theme"), &song));
        assert_eq!(grey(), Some(20));

        // The folder's `cassette.txt` is over the pick, on a theme with none too.
        assert!(f.follow(&d, on("a-theme"), &own_song));
        assert_eq!(grey(), Some(10));
        assert!(!f.follow(&d, on("b-theme"), &own_song), "the same tape");
        assert!(f.follow(&d, on("b-theme"), &song));
        assert_eq!(grey(), None);

        // The same files after a reopen are not news; changed ones are; a gone one is own.
        assert!(f.follow(&d, on("a-theme"), &song));
        f.look_again(true);
        assert!(!f.follow(&d, on("a-theme"), &song));
        tape(&d, "b", 30);
        assert!(!f.follow(&d, on("a-theme"), &song), "cached");
        f.look_again(true);
        assert!(f.follow(&d, on("a-theme"), &song));
        assert_eq!(grey(), Some(30));
        std::fs::remove_dir_all(d.join("cinder_cassette/tape/b")).unwrap();
        f.look_again(true);
        assert!(f.follow(&d, on("a-theme"), &song));
        assert_eq!(grey(), None, "gone: the theme's own, not the first");

        // Own pictures chosen while the theme is still v0.4's stays so.
        set("v5_theme", "");
        set("tape", "a");
        assert!(f.follow(&d, on("nocturne"), &song));
        assert_eq!(grey(), Some(10));
        drop(pick("nocturne", None));
        assert_eq!(settings::get("v5_theme").as_deref(), Some("nocturne"));
        assert!(f.follow(&d, on("nocturne"), &song));
        assert_eq!(grey(), None);

        // Look ▸ Theme lists them under a theme that takes them, the worn one marked; a tap picks.
        let s = Snapshot {
            looks: Arc::new(crate::looks::read(&d)),
            ..Default::default()
        };
        set("v5_theme", "cassette-clear");
        tape(&d, "b", 20);
        f.look_again(true);
        f.follow(&d, wanted(&s), &song);
        let tiles = |s: &Snapshot| {
            use crate::prefs::{rows, Group, What};
            let (rows, whats) = rows(Group::Themes, s, None);
            let i = whats.iter().position(|w| matches!(w, What::ArtTile))?;
            match &rows[i].kind {
                cinder_ui::set5::Kind::Tiles(t, on) => {
                    Some((t.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), *on))
                }
                _ => None,
            }
        };
        let shown = |on| {
            Some((
                ["Theme\u{2019}s own", "a", "b"].map(String::from).to_vec(),
                on,
            ))
        };
        assert_eq!(tiles(&s), shown(Some(0)));
        let adjust = crate::prefs::rows(crate::prefs::Group::Adjust, &s, None).1;
        let art = |w: &crate::prefs::What| matches!(w, crate::prefs::What::ArtTile);
        assert!(adjust.iter().any(art), "Adjust lists them too");
        crate::prefs::choose(crate::prefs::What::ArtTile, 2, &s);
        assert!(f.follow(&d, wanted(&s), &song));
        assert_eq!((tiles(&s), grey()), (shown(Some(2)), Some(20)));
        // One that is damaged leaves the theme's own, and the page says so.
        let says = |s: &Snapshot| {
            let (rows, _) = crate::prefs::rows(crate::prefs::Group::Themes, s, None);
            rows.iter()
                .any(|r| r.label.contains("can\u{2019}t be used"))
        };
        assert!(!says(&s));
        std::fs::write(d.join("cinder_cassette/tape/b/t.bmp"), "BM").unwrap();
        f.look_again(true);
        assert!(f.follow(&d, wanted(&s), &song));
        assert_eq!((tiles(&s), grey(), says(&s)), (shown(Some(2)), None, true));
        crate::prefs::choose(crate::prefs::What::ArtTile, 0, &s);
        assert!(f.follow(&d, wanted(&s), &song));
        assert_eq!((tiles(&s), grey(), says(&s)), (shown(Some(0)), None, false));
        set("v5_theme", "cinder");
        assert_eq!(tiles(&s), None);

        // No theme asks: let go.
        drop(pick("nocturne", Some("a")));
        assert!(f.follow(&d, on("nocturne"), &song));
        assert!(f.follow(&d, None, &song));
        assert!(chosen().is_none() && names().0.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
