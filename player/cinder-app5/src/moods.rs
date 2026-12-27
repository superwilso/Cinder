//! The model stays on the PC. Resolve paths only on the loader thread, and
//! discard its answer if USB storage or a second scan overtook it.
use crate::backend::{Cmd, Files, Snapshot};
use cinder_core::moods::{transfer::Library, Mood};
use std::{
    path::Path,
    sync::{mpsc::Sender, Arc},
};

pub const NAMES: [&str; 6] = [
    "Calm",
    "Focus",
    "Uplifting",
    "Energetic",
    "Melancholy",
    "Dance",
];
pub fn enabled() -> bool {
    crate::settings::flag("v5_moods", true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mix {
    Ranked(Mood),
    Similar(i64),
}
impl Mix {
    pub fn title(self) -> &'static str {
        cinder_ui::i18n::text(match self {
            Self::Ranked(m) => NAMES[m as usize],
            Self::Similar(_) => "Similar songs",
        })
    }
    pub fn encode(self) -> String {
        match self {
            Self::Ranked(m) => format!("mood|{}", m as usize),
            Self::Similar(id) => format!("similar|{id}"),
        }
    }
    pub fn ids(self, s: &Snapshot) -> Vec<i64> {
        if !enabled() {
            return vec![];
        }
        match self {
            Self::Ranked(m) => s.moods.songs(m).to_vec(),
            Self::Similar(id) => s
                .related
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default(),
        }
    }
}

fn read(files: &Files) -> Option<Library> {
    let roots = [Path::new("/contents"), Path::new("/contents_ext")];
    Library::load(roots[0], roots[1], |external, name, size| {
        let root = roots[usize::from(external)];
        // Exact relative paths only. Filename-only guesses can select a
        // different recording on the other drive.
        for dir in ["MUSIC", "Music", "music"] {
            let path = root.join(dir).join(name);
            let p = path.to_str()?;
            let Some(&id) = files.id.get(p) else { continue };
            if files.undecodable.contains(p) || !files.song.contains_key(&id) {
                return None;
            }
            let bytes = files
                .file
                .get(&id)
                .map(|f| f.bytes)
                .filter(|&b| b > 0)
                .or_else(|| path.metadata().ok().map(|m| m.len()));
            return (bytes == Some(size)).then_some(id);
        }
        None
    })
}

pub fn refresh(s: &mut Snapshot, tx: Sender<Cmd>) {
    s.mood_rev += 1;
    s.moods = Default::default();
    s.related = Default::default();
    if !enabled() {
        return;
    }
    let generation = s.mood_rev;
    let files = s.files.clone();
    let _ = std::thread::Builder::new()
        .name("moods".into())
        .spawn(move || {
            if let Some(lib) = read(&files) {
                let _ = tx.send(Cmd::Moods(generation, Arc::new(lib)));
            }
        });
}

/// Keep recent Song info results so Back can restore the list immediately.
pub fn query(s: &mut Snapshot, id: i64) {
    if !s.moods.contains(id) || s.related.iter().any(|r| r.0 == id) {
        return;
    }
    let ids = s.moods.similar(id);
    let cache = Arc::make_mut(&mut s.related);
    cache.insert(0, (id, ids));
    cache.truncate(32);
    s.mood_rev += 1;
}
