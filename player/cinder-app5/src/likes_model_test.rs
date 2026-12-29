//! The likes' files against a plain model of what the listener must see, over random starts, likes,
//! syncs, cards in and out, drives that cannot be written and power cuts. `LIKES_SEEDS` for more
//! runs: one in some thousands then finds the corner where a list misses a sync, the card is taken
//! out before it can be written, and a like made then is lost (`liked::behind`).

use crate::backend::Files;
use crate::likes_import::{open, song};
use cinder_core::{liked, likes};
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

const SONGS: [(i64, &str, &str); 4] = [
    (1, "/m/a", "One"),
    (2, "/m/b", "Two"),
    (3, "/n/c", "Three"),
    (4, "/n/d", "One"),
];
const KEYS: [&str; 3] = ["One", "Two", "Three"];
const FILES: [&str; 4] = [
    "cinder_liked.conf",
    "cinder_loved.tsv",
    "cinder_liked_import.tsv",
    "cinder_liked_import.tsv.done",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    None,
    Full,
    ReadOnly,
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

struct Pc {
    rows: BTreeSet<&'static str>,
    applied: bool,
}

struct World {
    root: PathBuf,
    card_in: bool,
    fault: [Fault; 2],
    lib: cinder_ui::Library,
    files: Files,
    mem: BTreeSet<i64>,
    pc: [Option<Pc>; 2],
    /// What the listener must see of each of `KEYS`; `None`: nothing is promised.
    want: [Option<bool>; 3],
    log: Vec<String>,
    syncs: u64,
}

fn parked(path: &str) -> i64 {
    let mut h = std::hash::DefaultHasher::new();
    path.hash(&mut h);
    (h.finish() | 1 << 63) as i64
}

impl World {
    fn new(seed: u64) -> World {
        let root = std::env::temp_dir().join(format!("li5_model_{}_{seed}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["d0", "d1"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let mut w = World {
            root,
            card_in: true,
            fault: [Fault::None; 2],
            lib: cinder_ui::Library::sample(),
            files: Files::default(),
            mem: BTreeSet::new(),
            pc: [None, None],
            want: [Some(false); 3],
            log: Vec::new(),
            syncs: 0,
        };
        w.library();
        w
    }

    fn library(&mut self) {
        let mut lib = cinder_ui::Library::sample();
        lib.songs.truncate(if self.card_in { 4 } else { 2 });
        self.files = Files::default();
        for (i, s) in lib.songs.iter_mut().enumerate() {
            (s.object_id, s.artist, s.title) = (SONGS[i].0, "Artist".into(), SONGS[i].2.into());
            self.files.path.insert(s.object_id, SONGS[i].1.into());
            self.files.song.insert(s.object_id, i);
        }
        self.lib = lib;
    }

    /// Drive `d`'s folder, wherever the card is.
    fn dir(&self, d: usize) -> PathBuf {
        match (d, self.card_in) {
            (1, false) => self.root.join("out"),
            _ => self.root.join(format!("d{d}")),
        }
    }

    fn lists(&self) -> [String; 2] {
        [0, 1].map(|d| {
            let p = self.root.join(format!("d{d}/cinder_liked.conf"));
            p.to_str().unwrap().to_string()
        })
    }

    fn set_card(&mut self, card_in: bool) {
        if card_in != self.card_in {
            let (a, b) = (
                self.dir(1),
                self.root.join(if card_in { "d1" } else { "out" }),
            );
            std::fs::rename(a, b).unwrap();
            self.card_in = card_in;
        }
    }

    fn set_fault(&mut self, d: usize, fault: Fault) {
        use std::os::unix::fs::PermissionsExt;
        let dir = self.dir(d);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        for tmp in ["cinder_liked.conf.tmp", "cinder_loved.tsv.tmp"] {
            let _ = std::fs::remove_dir(dir.join(tmp));
            if fault == Fault::Full {
                std::fs::create_dir(dir.join(tmp)).unwrap();
            }
        }
        if fault == Fault::ReadOnly {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        self.fault[d] = fault;
    }

    /// The eight files: what they say and when they were written.
    fn snap(&self) -> Vec<Option<(Vec<u8>, std::time::SystemTime)>> {
        let one = |p: PathBuf| {
            let at = std::fs::metadata(&p).ok()?.modified().ok()?;
            Some((std::fs::read(p).ok()?, at))
        };
        [0, 1]
            .iter()
            .flat_map(|d| FILES.map(|f| one(self.dir(*d).join(f))))
            .collect()
    }

    /// The power went after the first `keep` writes of `[list, copy]` on each drive and the two
    /// renames that follow them.
    fn cut(&mut self, before: &[Option<(Vec<u8>, std::time::SystemTime)>], rng: &mut Rng) {
        let after = self.snap();
        let writes: [&[usize]; 6] = [&[0], &[1], &[4], &[5], &[2, 3], &[6, 7]];
        let changed: Vec<_> = writes
            .iter()
            .filter(|w| w.iter().any(|&i| before[i] != after[i]))
            .collect();
        if changed.is_empty() {
            return;
        }
        let keep = rng.below(changed.len() as u64) as usize;
        self.log.push(format!(
            "  power cut after {keep} of {} writes",
            changed.len()
        ));
        let faults = self.fault;
        (0..2).for_each(|d| self.set_fault(d, Fault::None));
        for &i in changed[keep..].iter().flat_map(|w| w.iter()) {
            let p = self.dir(i / 4).join(FILES[i % 4]);
            match &before[i] {
                Some((body, at)) => {
                    std::fs::write(&p, body).unwrap();
                    let opened = std::fs::File::options().write(true).open(p).unwrap();
                    opened.set_modified(*at).unwrap();
                }
                None => drop(std::fs::remove_file(p)),
            }
        }
        (0..2).for_each(|d| self.set_fault(d, faults[d]));
    }

    /// Is `k` hearted: a song of the library's, or a like kept for one that is away.
    fn seen(&self, k: &str) -> bool {
        SONGS.iter().filter(|s| s.2 == k).any(|s| {
            (self.mem.contains(&s.0) && self.files.song.contains_key(&s.0))
                || self.mem.contains(&parked(s.1))
        })
    }

    /// A list on some drive still names `k` (the accepted way a like comes back).
    fn on_a_drive(&self, k: &str) -> bool {
        [0, 1].iter().any(|d| {
            let body = std::fs::read_to_string(self.dir(*d).join(FILES[0])).unwrap_or_default();
            body.lines()
                .any(|l| l.ends_with(&format!("\t{k}")) && l.starts_with("#\t"))
        })
    }

    fn only_on_card(&self, k: &str) -> bool {
        let names = |d: usize| {
            let body = std::fs::read_to_string(self.dir(d).join(FILES[0])).unwrap_or_default();
            body.lines()
                .any(|l| l.ends_with(&format!("\t{k}")) && l.starts_with("#\t"))
        };
        names(1) && !names(0)
    }

    /// The imports that have just taken hold, judged by the list: its note, or the file's new name.
    fn landed(&mut self, stamps: &[Option<String>; 2]) {
        let lists = self.lists();
        let taken = liked::taken(&[&lists[0], &lists[1]]);
        let mut rows = BTreeSet::new();
        let mut any = false;
        for d in 0..2 {
            let gone = !self.dir(d).join(likes::IMPORT_NAME).exists();
            let Some(pc) = self.pc[d].as_mut() else {
                continue;
            };
            let there = d == 0 || self.card_in;
            let held = stamps[d].as_ref().is_some_and(|s| taken.contains(s));
            if there && !pc.applied && (held || gone) {
                pc.applied = true;
                any = true;
                rows.extend(pc.rows.iter().copied());
            }
            if there && gone {
                self.pc[d] = None;
            }
        }
        if any {
            for (i, k) in KEYS.iter().enumerate() {
                let here = SONGS
                    .iter()
                    .any(|s| s.2 == *k && self.files.song.contains_key(&s.0));
                let named = rows.contains(k);
                self.want[i] = match named {
                    true => here.then_some(true),
                    false => (!self.on_a_drive(k)).then_some(false),
                };
            }
        }
    }

    fn start(&mut self, rng: &mut Rng) {
        self.library();
        let lists = self.lists();
        let stamps = [likes::stamp(&lists[0]), likes::stamp(&lists[1])];
        let before = self.snap();
        let (mem, saved) = open(&self.lib, &self.files, &[&lists[0], &lists[1]]);
        self.mem = mem;
        self.landed(&stamps);
        self.log.push(format!(
            "start: card {} faults {:?} -> {:?} saved={saved}",
            self.card_in,
            self.fault,
            self.mem.iter().map(|i| self.name(*i)).collect::<Vec<_>>()
        ));
        self.check();
        if rng.below(8) == 0 {
            self.cut(&before, rng);
            // The model keeps what it was promised; an import half-saved is judged at the next start.
            self.start(rng);
        }
    }

    fn name(&self, id: i64) -> String {
        match SONGS.iter().find(|s| s.0 == id || parked(s.1) == id) {
            Some(s) if id < 0 => format!("away:{}{}", s.2, s.0),
            Some(s) => format!("{}{}", s.2, s.0),
            None => id.to_string(),
        }
    }

    fn check(&self) {
        for (i, k) in KEYS.iter().enumerate() {
            // A library without the song's only copy shows nothing of it.
            let here = SONGS
                .iter()
                .any(|s| s.2 == *k && self.files.song.contains_key(&s.0));
            if let (Some(want), true) = (self.want[i], here) {
                // A like only the card's list holds goes and comes with the card.
                let carried = want && !self.card_in && self.only_on_card(k);
                if !carried {
                    assert_eq!(self.seen(k), want, "{k}\n{}", self.log.join("\n"));
                }
            }
        }
    }

    fn step(&mut self, rng: &mut Rng) {
        match rng.below(10) {
            0..=2 => self.start(rng),
            3..=5 => {
                // Like or unlike a song of the running library.
                let at = rng.below(self.lib.songs.len() as u64) as usize;
                let id = self.lib.songs[at].object_id;
                let before = self.snap();
                let was: Vec<bool> = KEYS.iter().map(|k| self.seen(k)).collect();
                if !self.mem.remove(&id) {
                    self.mem.insert(id);
                }
                let lists = self.lists();
                let done = liked::save(&[&lists[0], &lists[1]], &self.mem, |id| {
                    song(&self.lib, &self.files, id)
                });
                self.log
                    .push(format!("toggle {} saved={}", self.name(id), done.is_ok()));
                if done.is_ok() {
                    // The promise: what the listener did to this song stays done. An unlike may
                    // still come back from a drive that did not get it.
                    let at = SONGS.iter().position(|s| s.0 == id).unwrap();
                    let i = KEYS.iter().position(|k| *k == SONGS[at].2).unwrap();
                    let now = self.seen(KEYS[i]);
                    self.want[i] = (now || !self.on_a_drive(KEYS[i])).then_some(now);
                } else {
                    // Said "Not saved": nothing is promised of what this changed.
                    for (i, k) in KEYS.iter().enumerate() {
                        if self.seen(k) != was[i] {
                            self.want[i] = None;
                        }
                    }
                }
                if rng.below(10) == 0 {
                    self.cut(&before, rng);
                    for (i, k) in KEYS.iter().enumerate() {
                        if self.seen(k) != was[i] {
                            self.want[i] = None;
                        }
                    }
                    self.start(rng);
                }
            }
            6 => {
                let d = usize::from(rng.below(5) == 0);
                if d == 1 && !self.card_in {
                    return;
                }
                let rows: BTreeSet<&str> = KEYS.into_iter().filter(|_| rng.below(2) == 0).collect();
                let body: String = rows.iter().map(|k| format!("Artist\t{k}\n")).collect();
                let fault = self.fault[d];
                self.set_fault(d, Fault::None);
                let file = self.dir(d).join(likes::IMPORT_NAME);
                std::fs::write(&file, format!("# artist\ttitle\n{body}")).unwrap();
                // Each sync at its own time: the kernel's file clock is coarser than this test.
                self.syncs += 1;
                let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(self.syncs);
                let opened = std::fs::File::options().write(true).open(&file).unwrap();
                opened.set_modified(at).unwrap();
                self.set_fault(d, fault);
                self.log.push(format!("sync to drive {d}: {rows:?}"));
                self.pc[d] = Some(Pc {
                    rows,
                    applied: false,
                });
                // USB storage ends with the library opened again.
                self.start(rng);
            }
            7 => {
                let card_in = !self.card_in;
                self.set_card(card_in);
                self.log
                    .push(format!("card {}", if card_in { "in" } else { "out" }));
                if rng.below(4) != 0 {
                    self.start(rng);
                } else if !card_in {
                    // Pulled while running: the library still lists its songs.
                    self.log.push("  (no reload yet)".into());
                }
            }
            _ => {
                let d = rng.below(2) as usize;
                let fault =
                    [Fault::None, Fault::None, Fault::Full, Fault::ReadOnly][rng.below(4) as usize];
                self.set_fault(d, fault);
                self.log.push(format!("drive {d}: {fault:?}"));
            }
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        (0..2).for_each(|d| self.set_fault(d, Fault::None));
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn likes_hold_to_the_model() {
    let n: u64 = std::env::var("LIKES_SEEDS").map_or(300, |v| v.parse().unwrap());
    let mut failed = std::collections::BTreeMap::<usize, String>::new();
    let mut count = 0;
    for seed in 1..=n {
        let r = std::panic::catch_unwind(|| {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut w = World::new(seed);
            for _ in 0..14 {
                w.step(&mut rng);
            }
        });
        if let Err(e) = r {
            count += 1;
            let text = e.downcast_ref::<String>().cloned().unwrap_or_default();
            let len = text.lines().count();
            failed.entry(len).or_insert(format!("seed {seed}: {text}"));
        }
    }
    assert!(
        count == 0,
        "{count} of {n} failed; the shortest:\n{}",
        failed
            .values()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
    );
}
