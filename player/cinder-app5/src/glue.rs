//! "Keep with next": a song that always plays right after another, in this order, however the
//! list is shuffled.
//!
//! Three places keep such a join, and none is a second copy of another:
//! - a playlist keeps its own in its `.m3u8` (`#CINDER-GLUE`, `cinder_core::playlists`), per
//!   occurrence, so a song listed twice can be joined in one place only;
//! - **Everywhere**, **this album** and **this artist** are kept here, in `glue5.conf` beside
//!   `shelf5.conf`. v0.4 never reads that file, so rolling back loses these joins and nothing else.
//!
//! Joins are kept by file path, not by id or row: a rescan can renumber songs, the path stays. A
//! join whose song is gone simply does not apply, and applies again if the file comes back.
//! [`runs`] turns the joins that apply to a list into the glue flags `shuffle::deal_glued` takes.

use crate::backend::Cmd;
use crate::shelf::Place;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

/// Where a join holds. [`Scope::Playlist`] is never saved here: it is a playlist's own glue, read
/// from the playlist, so every kind of join reaches the shuffle the same way.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Everywhere,
    /// An album's name, as the album page names it.
    Album(String),
    Artist(String),
    Playlist(i64),
}

impl Scope {
    /// The join holds when the list was started from `place`.
    fn holds_in(&self, place: Option<&Place>) -> bool {
        match (self, place) {
            (Scope::Everywhere, _) => true,
            (Scope::Album(a), Some(Place::Album(_, name))) => a == name,
            (Scope::Artist(a), Some(Place::Artist(name))) => a == name,
            (Scope::Playlist(a), Some(Place::Playlist(id, _))) => a == id,
            _ => false,
        }
    }
}

/// `to` plays right after `from`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link<T> {
    pub scope: Scope,
    pub from: T,
    pub to: T,
}

/// Why a join was not made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A song cannot follow itself.
    Itself,
    /// The song already has another one after it (or the other already has one before it).
    Taken,
    /// The joins would run in a circle.
    Circle,
    /// A path or a name the file cannot hold.
    Unkeepable,
    /// The file is there and cannot be read: a join made now would be the only one left in it.
    Unread,
}

impl Refusal {
    pub fn words(&self) -> &'static str {
        let text = cinder_ui::i18n::text;
        match self {
            Refusal::Itself => text("A song cannot follow itself"),
            Refusal::Taken => text("Already kept with another song"),
            Refusal::Circle => text("That would make a circle"),
            Refusal::Unkeepable => text("Cannot keep this one"),
            Refusal::Unread => text("Not saved: the storage is busy or full"),
        }
    }
}

/// Every saved join, as the file holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Links(pub Vec<Link<String>>);

fn clean(s: &str) -> bool {
    !s.contains(['\t', '\n', '\r'])
}

impl Links {
    /// One join a line, tab separated: `e from to`, `a album from to`, `r artist from to`. A line
    /// that does not read is skipped, so a half-written or newer file costs only that line.
    pub fn parse(body: &str) -> Links {
        let mut all = Links::default();
        for line in body.lines() {
            let w: Vec<&str> = line.split('\t').collect();
            let (scope, from, to) = match w[..] {
                ["e", from, to] => (Scope::Everywhere, from, to),
                ["a", name, from, to] => (Scope::Album(name.into()), from, to),
                ["r", name, from, to] => (Scope::Artist(name.into()), from, to),
                _ => continue,
            };
            // A hand-edited file may hold what `add` would refuse; keep the first of each.
            let _ = all.add(scope, from, to);
        }
        all
    }

    pub fn encode(&self) -> String {
        let mut out = String::new();
        for l in &self.0 {
            match &l.scope {
                Scope::Everywhere => out += &format!("e\t{}\t{}\n", l.from, l.to),
                Scope::Album(n) => out += &format!("a\t{n}\t{}\t{}\n", l.from, l.to),
                Scope::Artist(n) => out += &format!("r\t{n}\t{}\t{}\n", l.from, l.to),
                Scope::Playlist(_) => {}
            }
        }
        out
    }

    /// Joins that can meet in one list: the same scope, or one of them Everywhere.
    fn meets<'a>(&'a self, scope: &'a Scope) -> impl Iterator<Item = &'a Link<String>> {
        self.0.iter().filter(move |l| {
            l.scope == *scope || l.scope == Scope::Everywhere || *scope == Scope::Everywhere
        })
    }

    /// Make `to` follow `from` in `scope`. A song can follow one song and be followed by one, and
    /// a chain never closes on itself.
    pub fn add(&mut self, scope: Scope, from: &str, to: &str) -> Result<(), Refusal> {
        if matches!(scope, Scope::Playlist(_)) || !clean(from) || !clean(to) {
            return Err(Refusal::Unkeepable);
        }
        if let Scope::Album(n) | Scope::Artist(n) = &scope {
            if !clean(n) {
                return Err(Refusal::Unkeepable);
            }
        }
        if from == to {
            return Err(Refusal::Itself);
        }
        if self
            .0
            .iter()
            .any(|l| l.scope == scope && l.from == from && l.to == to)
        {
            return Ok(());
        }
        let others: Vec<&Link<String>> = self.meets(&scope).collect();
        if others.iter().any(|l| l.from == from || l.to == to) {
            return Err(Refusal::Taken);
        }
        // Walk on from `to`: reaching `from` would close the circle.
        let next: HashMap<&str, &str> = others.iter().map(|l| (&*l.from, &*l.to)).collect();
        let mut at = to;
        for _ in 0..=others.len() {
            match next.get(at) {
                Some(n) if *n == from => return Err(Refusal::Circle),
                Some(n) => at = n,
                None => break,
            }
        }
        self.0.push(Link {
            scope,
            from: from.into(),
            to: to.into(),
        });
        Ok(())
    }

    /// Take away the join that has `from` before it in `scope`. True if there was one.
    pub fn remove(&mut self, scope: &Scope, from: &str) -> bool {
        let n = self.0.len();
        self.0.retain(|l| !(l.scope == *scope && l.from == from));
        self.0.len() != n
    }

    /// Forget every join that mentions `path` (the file was deleted on purpose).
    pub fn forget(&mut self, path: &str) {
        self.0.retain(|l| l.from != path && l.to != path);
    }

    /// The joins whose two files the library has now.
    pub fn in_library(&self, id_of: impl Fn(&str) -> Option<i64>) -> Vec<Link<i64>> {
        self.0
            .iter()
            .filter_map(|l| {
                Some(Link {
                    scope: l.scope.clone(),
                    from: id_of(&l.from)?,
                    to: id_of(&l.to)?,
                })
            })
            .collect()
    }
}

/// `from → to` for the joins that hold in a list started from `place`. Where two disagree (a song
/// with two followers, one scope against another) the earlier one wins and the later is ignored.
pub fn holding(links: &[Link<i64>], place: Option<&Place>) -> HashMap<i64, i64> {
    let mut out: HashMap<i64, i64> = HashMap::new();
    let mut taken: HashSet<i64> = HashSet::new();
    for l in links.iter().filter(|l| l.scope.holds_in(place)) {
        if !out.contains_key(&l.from) && !taken.contains(&l.to) {
            out.insert(l.from, l.to);
            taken.insert(l.to);
        }
    }
    out
}

/// `ids` with every joined song moved up behind the one it follows, as the order to give
/// `deal_glued` (indices into `ids`) and its glue flags (`glue[k]`: row `k` of that order stays
/// with row `k - 1`). A song listed twice joins at its first place only. Songs that are not in
/// `ids` do not count, and a circle (which `Links::add` refuses, but a list of joins from three
/// sources can still make) is left unjoined.
pub fn runs(pairs: &HashMap<i64, i64>, ids: &[i64]) -> (Vec<usize>, Vec<bool>) {
    let mut first: HashMap<i64, usize> = HashMap::new();
    for (i, id) in ids.iter().enumerate() {
        first.entry(*id).or_insert(i);
    }
    let follows: HashSet<usize> = ids
        .iter()
        .filter_map(|id| pairs.get(id).and_then(|to| first.get(to)))
        .copied()
        .collect();
    let mut placed = vec![false; ids.len()];
    let (mut order, mut glue) = (Vec::with_capacity(ids.len()), Vec::with_capacity(ids.len()));
    let chain =
        |start: usize, placed: &mut [bool], order: &mut Vec<usize>, glue: &mut Vec<bool>| {
            let mut at = start;
            let mut joined = false;
            loop {
                placed[at] = true;
                order.push(at);
                glue.push(joined);
                match pairs.get(&ids[at]).and_then(|to| first.get(to)) {
                    // A first copy only: a later copy of the same song is a row of its own.
                    Some(&n) if !placed[n] && first[&ids[at]] == at => (at, joined) = (n, true),
                    _ => return,
                }
            }
        };
    for i in 0..ids.len() {
        if !placed[i] && !follows.contains(&i) {
            chain(i, &mut placed, &mut order, &mut glue);
        }
    }
    // What is left sat in a circle.
    for i in 0..ids.len() {
        if !placed[i] {
            chain(i, &mut placed, &mut order, &mut glue);
        }
    }
    (order, glue)
}

// ── The saved joins ──────────────────────────────────────────────────────────────────────────

struct Saved {
    links: Links,
    /// `links` holds what the file does. Until it was read it may only look empty (the drive is not
    /// there yet as Cinder starts, or cannot be read).
    loaded: bool,
    /// When it was last looked for in vain.
    tried: Option<Instant>,
}

static STORE: Mutex<Saved> = Mutex::new(Saved {
    links: Links(Vec::new()),
    loaded: false,
    tried: None,
});

fn file() -> Option<String> {
    let path = crate::settings::dir()?.join("glue5.conf");
    Some(path.to_string_lossy().into_owned())
}

fn lock() -> std::sync::MutexGuard<'static, Saved> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

impl Saved {
    /// Read the file if it was not yet. No file is no joins, and is looked for again.
    fn read(&mut self) -> std::io::Result<()> {
        // The settings folder is known once they are loaded; until then there is nothing to read.
        let Some(path) = file().filter(|_| !self.loaded) else {
            return Ok(());
        };
        self.tried = Some(Instant::now());
        if let Some(body) = cinder_core::read_if_there(path)? {
            self.links = Links::parse(&String::from_utf8_lossy(&body));
            self.loaded = true;
        }
        Ok(())
    }
}

/// Every draw asks, so a file that is not there is looked for every two seconds only.
pub fn links() -> Links {
    let mut s = lock();
    if s.tried.is_none_or(|t| t.elapsed().as_secs() >= 2) {
        let _ = s.read();
    }
    s.links.clone()
}

/// A computer had the drive: its file is the newest, unless one is still to be written here.
pub fn reread() {
    if file().is_some_and(|p| !crate::unsaved::waiting(&p)) {
        let mut s = lock();
        (s.loaded, s.tried) = (false, None);
    }
}

/// Change the joins and hand the file's new text to the backend, in the order they were made.
fn edit<R>(f: impl FnOnce(&mut Links) -> R) -> Result<R, Refusal> {
    let mut s = lock();
    if let Err(e) = s.read() {
        eprintln!("cinder-app5: the songs kept together could not be read: {e}");
        return Err(Refusal::Unread);
    }
    let before = s.links.clone();
    let out = f(&mut s.links);
    if let Some(path) = file().filter(|_| s.links != before) {
        s.loaded = true;
        crate::backend().send(Cmd::Write(path, s.links.encode(), None));
    }
    Ok(out)
}

pub fn link(scope: Scope, from: &str, to: &str) -> Result<(), Refusal> {
    edit(|l| l.add(scope, from, to))?
}

/// Whether there was one to take off.
pub fn unlink(scope: &Scope, from: &str) -> Result<bool, Refusal> {
    edit(|l| l.remove(scope, from))
}

pub fn forget(path: &str) {
    // Unread, it stays in the file, and applies to nothing: its song is gone.
    let _ = edit(|l| l.forget(path));
}

/// Start again from nothing and from no file: tests share the process.
#[cfg(test)]
pub fn reset() {
    *STORE.lock().unwrap_or_else(|e| e.into_inner()) = Saved {
        links: Links::default(),
        loaded: false,
        tried: None,
    };
}

#[cfg(test)]
mod tests;
