//! The backend thread: it owns the state and applies commands, and after each change it publishes
//! an immutable snapshot. Nothing here draws, and the UI never waits for it. A shell call only
//! sends a command (`send`), and reading state (`snapshot`) is a pointer clone.

use crate::covers::{self, Want};
use crate::queue::{renumber::Moves, Queue};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Where a slow resource is. The UI draws a placeholder (or the busy ring) while `Loading`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadState {
    /// Never asked for (host tests, the harness before its first open).
    #[default]
    None,
    Loading,
    Ready,
    /// The open failed with this `cinder_db_open` code.
    Failed(i32),
}

/// What the backend is asked to do. Each shell entry point that changes state becomes one of these.
pub enum Cmd {
    Moods(u64, Arc<cinder_core::moods::transfer::Library>),
    Similar(i64),
    ReloadMoods,
    NowPlaying {
        uri: String,
        progress: f32,
        playing: bool,
        battery: u8,
    },
    /// Preview gave the player back: this song is the one playing, and its listen starts (from
    /// zero when `fresh`, a kept clip; else where the old queue's song was).
    Handoff {
        uri: String,
        fresh: bool,
    },
    /// Once a second from the shell while the player service has a song (`cinder_set_play_position`).
    Position {
        cur_ms: i32,
        total_ms: i32,
        playing: bool,
    },
    /// Play or pause was just decided (`cinder_set_playing`): the button does not wait for the next
    /// position report.
    Playing(bool),
    /// Playback was moved to this ms.
    Seek(i32),
    Clock(String),
    Battery(u8),
    /// The library is being read again, or that is over.
    Rescan(bool),
    /// Like a song, or take the like back.
    Like(i64),
    /// A song's stars, 0 clears them.
    Rate(i64, u8),
    /// Song info opened: read the facts that take a moment (the file's size).
    Info(i64),
    /// A page opened that needs a file's word: an album's ReplayGain, a playlist's date.
    Extra(crate::pages::Kind),
    /// A playlist edit.
    List(crate::lists::Edit),
    /// A smart playlist kept (with the id of the one it replaces), or the rules' list read again.
    View(cinder_ui::views::SavedView, Option<i64>),
    /// Before a power off: what waits to be tried again is written, then the sender hears.
    Flush(Sender<()>),
    /// Read the playlist files again: the card's were not there when the library opened.
    Playlists,
    /// Read the palettes in this folder (`/contents`), and of its themes those in use.
    Looks(std::path::PathBuf),
    /// Read every theme there, for the page that shows them; then that list.
    Themes(std::path::PathBuf),
    Listed(Box<crate::looks::Looks>),
    /// Look for playlist cover pictures on both drives; then that list.
    Pictures,
    PicturesListed(Vec<std::path::PathBuf>),
    /// Another theme is in force: read its pictures (`Own::dress`, after every command).
    Dress,
    /// A big cover is wanted, or has been made.
    Want(Want),
    Cover(Want, Arc<cinder_ui::art::Image>),
    /// Lyrics or a cover just fetched from the internet (`fetch.rs`).
    Fetched(crate::fetch::Fetched),
    /// Album thumbnails, some or all of them.
    Thumbs(Vec<(i64, Arc<cinder_ui::art::Image>)>),
    /// The artists' own photos found on the drives, and their 48 px thumbnails by artist name.
    Photos(
        std::collections::BTreeMap<String, std::path::PathBuf>,
        Vec<(String, Arc<cinder_ui::art::Image>)>,
    ),
    /// Hide (true) or show an artist's own photo; the file is never touched.
    HidePhoto(String, bool),
    /// Each album's song and cover key, for the grid.
    GridKeys(Arc<crate::covers::GridKeys>),
    /// The grid shows these albums (and a page ahead) at this cell edge.
    GridWant(Vec<i64>, i32),
    /// Grid covers made at this edge.
    Grid(i32, Vec<(i64, Arc<cinder_ui::art::Image>)>),
    /// The shell is through its boot work: the covers may start (`cinder_art_cache_start`).
    StartCovers,
    /// Up Next, the play position and the Shelf, after the library has arrived.
    Resume(String, String, String),
    /// Persist the latest queue, playback position and Shelf.
    Persist,
    /// Replace a whole file, such as audiobook bookmarks, and say these words once it is done.
    Write(String, String, Option<&'static str>),
    /// Scrobbles go to this file, as this client.
    Scrobble(String, String),
    /// The listen clock: playing or not, and the ms since the last of these.
    Listen(bool, u64),
    /// Write a setting's line.
    Save(crate::settings::Save),
    /// Try the settings that could not be written.
    SaveAgain,
    Phone(crate::phone::Action),
    /// Delete these files (the song's, or an album's) and rescan; the title is for the toast.
    Delete(Vec<String>, String),
    /// Sort as if a leading "The" were not there.
    IgnoreThe(bool),
    /// The audiobooks' folders in Folders, or not.
    BookFolders(bool),
    /// A library open has started (on the shell's worker thread, see `cinder_db_open`).
    LibLoading,
    /// It finished: the new library and its files, or the code it failed with.
    Library(Result<Built, i32>),
    /// Tests only: a slow command, standing in for a library reload or a file write.
    #[cfg(test)]
    Sleep(u64),
}

/// A finished library: its rows, its files, and what is liked.
pub struct Built {
    pub library: Arc<cinder_ui::Library>,
    pub files: Arc<Files>,
    pub liked: BTreeSet<i64>,
    /// `liked` is what its files hold.
    pub likes_saved: bool,
    pub playlists: Vec<cinder_ui::model::PlaylistRow>,
    /// The store, for the cover threads.
    pub path: String,
    /// The playlist files, for the edits.
    pub store: cinder_core::playlists::Store,
}

/// Where each song is on the drive, built with the library: what a tap hands the shell to play,
/// and how the playing file is found in the library.
#[derive(Default)]
pub struct Files {
    /// object id -> file path.
    pub path: HashMap<i64, String>,
    /// file path -> object id.
    pub id: HashMap<String, i64>,
    /// object id -> its row in `library.songs`.
    pub song: HashMap<i64, usize>,
    /// Files PlayerService cannot decode (FLAC wider than 24 bits); the shell leaves them out.
    pub undecodable: HashSet<String>,
    /// object id -> the scanner's size, sample rate and bit depth of its file.
    pub file: HashMap<i64, cinder_db::FileFacts>,
}

impl Files {
    pub fn read(db: &cinder_db::Db, lib: &cinder_ui::Library) -> Files {
        let paths = db.paths().unwrap_or_default();
        Files {
            id: paths.iter().map(|(id, p)| (p.clone(), *id)).collect(),
            path: paths.into_iter().collect(),
            song: rows_of(lib),
            undecodable: db.undecodable_paths().into_iter().collect(),
            file: db
                .file_facts()
                .unwrap_or_default()
                .into_iter()
                .map(|f| (f.object_id, f))
                .collect(),
        }
    }

    /// The song a playlist's line names. `Db::tracks_by_filenames`' three steps, so a list reads
    /// the same after an edit as it did when the library opened: the path as written, a path
    /// relative to somewhere, then the file's name alone, if only one song has it.
    // ponytail: a miss reads every path; playlists are small and this runs on the backend thread.
    pub fn find(&self, uri: &str) -> Option<i64> {
        let clean = uri.replace('\\', "/").replace("%20", " ");
        if let Some(id) = self.id.get(uri).or_else(|| self.id.get(&clean)) {
            return Some(*id);
        }
        let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        let name = base(&clean);
        let same = || self.path.iter().filter(|(_, p)| base(p) == name);
        let near = |p: &str| p.ends_with(&clean) || clean.ends_with(p);
        let first = same().filter(|(_, p)| near(p)).map(|(id, _)| *id).min();
        first.or_else(|| {
            let mut one = same().map(|(id, _)| *id);
            one.next().filter(|_| one.next().is_none())
        })
    }
}

pub fn rows_of(lib: &cinder_ui::Library) -> HashMap<i64, usize> {
    let rows = lib.songs.iter().enumerate();
    rows.map(|(i, r)| (r.object_id, i)).collect()
}

/// Song info's rows: what, and its value.
pub type Facts = Vec<(&'static str, String)>;

/// Everything the UI may read, as of one moment. Cheap to share: the UI holds an `Arc`.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub moods: Arc<cinder_core::moods::transfer::Library>,
    pub related: Arc<Vec<(i64, Vec<i64>)>>,
    pub mood_rev: u64,
    /// Bumped on every publish, so the UI repaints only when something changed.
    pub version: u64,
    pub title: String,
    pub artist: String,
    /// The playing song's cover key, as its library row draws it.
    pub art: String,
    /// The playing file, and its object id when the library has it.
    pub uri: String,
    pub now_id: Option<i64>,
    pub progress: f32,
    pub playing: bool,
    /// "1:47" and "-2:45", from the last position report; empty until there is one.
    pub elapsed: String,
    pub remaining: String,
    /// The song's length, 0 until a report gives it.
    pub total_ms: i32,
    /// "FLAC", "FLAC HR": the playing file's kind.
    pub badge: String,
    /// "14:32".
    pub clock: String,
    pub battery: u8,
    /// The library is being read again (Library ▸ Database says so).
    pub rescan: bool,
    pub library: Arc<cinder_ui::Library>,
    /// Phone library indices are valid only until the next successful scan.
    pub library_rev: u64,
    pub album_art: Arc<HashMap<i64, u64>>,
    pub files: Arc<Files>,
    pub lib: LoadState,
    pub liked: Arc<BTreeSet<i64>>,
    /// Stars and plays since the library was built; the rest are in its stats.
    pub rated: Arc<HashMap<i64, cinder_ui::model::TrackStat>>,
    /// The CUE sheet beside the playing file, when it has one (`cue_tracks.rs`).
    pub cue: Option<Arc<cinder_core::cue::Sheet>>,
    /// The sheet's track Now Playing names, or None until it names one (again).
    pub cue_at: Option<usize>,
    /// The playing song's words.
    pub lyrics: Option<Arc<cinder_ui::lyrics::Lyrics>>,
    /// Where the song was, and when: the words follow between reports.
    pub pos_ms: i32,
    pub pos_at: Option<std::time::Instant>,
    /// Song info's facts, for this song.
    pub info: Option<Arc<(i64, Facts)>>,
    /// What the last [`Cmd::Extra`] found, and for which page.
    pub extra: Option<Arc<(crate::pages::Kind, crate::pages::Extra)>>,
    pub playlists: Arc<Vec<cinder_ui::model::PlaylistRow>>,
    pub thumbs: Arc<cinder_ui::lib5::Thumbs>,
    /// The grid's covers at its cell edge (`grid_edge`), only those it wants now.
    pub grid: Arc<cinder_ui::lib5::Thumbs>,
    pub grid_edge: i32,
    /// The big covers, by [`Slot::index`], and what each is of.
    pub covers: [Option<(Want, Arc<cinder_ui::art::Image>)>; crate::covers::SLOTS],
    /// What to tell the listener, numbered so each is said once.
    pub say: (u64, String),
    /// How many playlists were made, and the last one's id.
    pub made: (u64, i64),
    /// The themes and palettes there are.
    pub looks: Arc<crate::looks::Looks>,
    /// The last listing of cover pictures, numbered so the sheet can tell a new one.
    pub pictures: (u64, Arc<Vec<std::path::PathBuf>>),
}

impl Snapshot {
    /// `uri` is the playing file from now on: the old one's times, words and CUE sheet go.
    fn change_file(&mut self, uri: String) {
        self.uri = uri;
        self.clear_time();
        self.cue = crate::cue_tracks::load(&self.uri);
        self.cue_at = None;
        self.lyrics = cinder_core::lyrics::load_for(&self.uri).map(Arc::new);
    }

    /// A newly selected file can have no known length. Clear the previous clock even then.
    fn clear_time(&mut self) {
        (self.total_ms, self.pos_ms, self.pos_at, self.progress) = (0, 0, None, 0.0);
        self.elapsed.clear();
        self.remaining.clear();
    }

    /// Put the bar and the times at `cur` of `total` ms.
    fn place(&mut self, cur: i32, total: i32) {
        use cinder_core::library::fmt_time;
        if total > 0 {
            let cur = cur.clamp(0, total);
            (self.pos_ms, self.pos_at) = (cur, Some(std::time::Instant::now()));
            self.total_ms = total;
            self.progress = cur as f32 / total as f32;
            self.elapsed = fmt_time(cur as i64);
            self.remaining = format!("-{}", fmt_time((total - cur) as i64));
        }
    }

    /// The library's row for a song.
    pub fn song(&self, id: i64) -> Option<&cinder_ui::model::SongRow> {
        self.library.songs.get(*self.files.song.get(&id)?)
    }

    /// The row to show for a file: a song, or an audiobook's chapter. A book is no song: it is
    /// not scrobbled, shuffled or counted, and those ask [`Snapshot::song`].
    pub fn row(&self, id: i64) -> Option<&cinder_ui::model::SongRow> {
        let chapters = || self.library.books.iter().flat_map(|b| &b.chapters);
        self.song(id)
            .or_else(|| chapters().find(|c| c.object_id == id))
    }

    /// Show the library duration until the service reports the new track's precise time.
    fn place_from_library(&mut self, pos_ms: i32) {
        let secs = self
            .now_id
            .and_then(|id| self.row(id))
            .and_then(|r| cinder_ui::song_lists::dur_secs(&r.dur));
        if let Some(secs) = secs {
            self.place(pos_ms, (secs as i32).saturating_mul(1000));
        }
    }

    pub fn rating(&self, id: i64) -> u8 {
        self.stat(id).rating
    }

    pub fn stat(&self, id: i64) -> cinder_ui::model::TrackStat {
        let built = || self.library.stat(id);
        self.rated.get(&id).copied().unwrap_or_else(built)
    }

    /// The ms of the song now: the last report, and the time since it while it plays.
    pub fn now_ms(&self) -> u32 {
        let since = match self.pos_at {
            Some(at) if self.playing => at.elapsed().as_millis().min(5_000) as i32,
            _ => 0,
        };
        (self.pos_ms + since).max(0) as u32
    }
}

/// The playing file's title and artist from the library, or its file name when it has none.
fn name_playing(s: &mut Snapshot) {
    s.now_id = s.files.id.get(&s.uri).copied();
    let ext = s.uri.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
    let row = s.now_id.and_then(|id| s.row(id));
    let hires = row.is_some_and(|r| r.is_hires);
    let named = row.map(|r| (r.title.clone(), r.artist.clone(), r.art.clone()));
    s.badge = match ext.len() {
        1..=4 if hires => format!("{ext} HR"),
        1..=4 => ext,
        _ => String::new(),
    };
    match named {
        Some(names) => (s.title, s.artist, s.art) = names,
        None => {
            let name = s.uri.rsplit('/').next().unwrap_or(&s.uri);
            s.title = name
                .rsplit_once('.')
                .map_or(name, |(stem, _)| stem)
                .to_string();
            s.artist.clear();
            s.art.clear();
        }
    }
}

pub struct Backend {
    tx: Mutex<Sender<Cmd>>,
    snap: Arc<Mutex<Arc<Snapshot>>>,
}

impl Backend {
    pub fn start(queue: Arc<Mutex<Queue>>) -> Backend {
        let (tx, rx) = channel();
        let snap = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let out = snap.clone();
        let own = Own::new(tx.clone(), queue);
        std::thread::Builder::new()
            .name("cinder-backend".into())
            .spawn(move || run(rx, out, own))
            .expect("backend thread");
        Backend {
            tx: Mutex::new(tx),
            snap,
        }
    }

    /// Queue a command. Never blocks on the backend's work.
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.lock().unwrap().send(c);
    }

    /// The latest published state. The lock is held only to clone a pointer.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.lock().unwrap().clone()
    }
}

/// The backend on the caller's thread, so that `ui/stress_tests.rs` repeats from its seed.
#[cfg(test)]
pub struct Direct {
    own: Own,
    rx: Receiver<Cmd>,
    pub s: Snapshot,
}

#[cfg(test)]
impl Direct {
    pub fn new(s: Snapshot, queue: Arc<Mutex<Queue>>) -> Direct {
        let (tx, rx) = channel();
        Direct {
            own: Own::new(tx, queue),
            rx,
            s,
        }
    }

    pub fn send(&mut self, c: Cmd) -> Arc<Snapshot> {
        // On a thread of its own, as on the player: the UI's thread-locals are not the backend's.
        let Direct { own, rx, s } = self;
        std::thread::scope(|t| {
            let work = t.spawn(move || {
                let mut changed = apply(s, own, c);
                while let Ok(c) = rx.try_recv() {
                    changed |= apply(s, own, c);
                }
                s.version += u64::from(changed);
                Arc::new(s.clone())
            });
            work.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    }
}

/// What the backend keeps to itself: the playlist files and the cover threads.
struct Own {
    tx: Sender<Cmd>,
    store: cinder_core::playlists::Store,
    path: String,
    covers: Option<Sender<covers::Ask>>,
    queue: Arc<Mutex<Queue>>,
    listen: cinder_core::stats::Listen,
    scrob: Option<cinder_core::scrobble::Scrobbler>,
    /// Wanted before there was a library to find it in.
    wants: Vec<Want>,
    /// The last cover each slot asked for, to ask again when a fetched one arrives for that song.
    wanted: [Option<Want>; covers::SLOTS],
    /// The boot work is done: the thumbnails may be read.
    ready: bool,
    /// The playlist files are to be read again once the library being built is in.
    reread: bool,
    /// Likes and stars given while it is being built, or not written yet.
    late: crate::late::Late,
    unsaved: crate::unsaved::Unsaved,
    alive: Arc<AtomicBool>,
    grid: Option<Sender<covers::GridWant>>,
    grid_keys: Arc<covers::GridKeys>,
    /// The albums the grid wants: covers for others are dropped.
    grid_want: Vec<i64>,
    /// The smart playlists (`cinder_views.conf`).
    views: Vec<cinder_ui::views::SavedView>,
    /// The skin or tape read for the theme.
    art: crate::art_choice::Follow,
    /// The theme last dressed, and the skin or tape (`art_choice::rev`) it was given.
    dressed: Option<(String, u64)>,
}

impl Own {
    fn new(tx: Sender<Cmd>, queue: Arc<Mutex<Queue>>) -> Own {
        Own {
            tx,
            queue,
            listen: Default::default(),
            scrob: None,
            store: Default::default(),
            path: String::new(),
            covers: None,
            wants: Vec::new(),
            wanted: Default::default(),
            ready: false,
            reread: false,
            late: Default::default(),
            unsaved: Default::default(),
            alive: Default::default(),
            grid: None,
            grid_keys: Default::default(),
            grid_want: Vec::new(),
            views: Vec::new(),
            art: Default::default(),
            dressed: None,
        }
    }

    /// The library that is open has the late likes and stars. The next one brings them from the
    /// files, but for those still to be written.
    fn forget_late(&mut self) {
        if !self.unsaved.likes {
            self.late.liked.clear();
        }
        if !self.unsaved.stats_wait() {
            self.late.stars.clear();
        }
    }

    /// Read and build the thumbnails of the library that is open.
    fn thumbs(&mut self) {
        if self.ready && !self.path.is_empty() {
            self.alive.store(false, Ordering::SeqCst);
            self.alive = Arc::new(AtomicBool::new(true));
            covers::photos(self.tx.clone(), self.alive.clone());
            covers::pictures(
                crate::playlist_picture::all(),
                self.tx.clone(),
                self.alive.clone(),
            );
            covers::thumbs(self.path.clone(), self.tx.clone(), self.alive.clone());
        }
    }

    /// The playing file is another one, or the library can name it now. Its album may bring a sound.
    fn named(&mut self, s: &mut Snapshot) {
        // The file's own names go back on: a sheet's track is named again.
        s.cue_at = None;
        name_playing(s);
        // A clip is not the listener's music: its album's sound must not be set (and saved).
        if crate::preview::holding() {
            return;
        }
        let (saves, words) = crate::presets::follow(s);
        for w in saves {
            // Behind the writes already waiting: one of those can be an older value of the same key.
            let _ = self.tx.send(Cmd::Save(w));
        }
        if let Some(words) = words {
            s.say = (s.say.0 + 1, words);
        }
    }

    /// Read the pictures of the theme in force, and let go of the last one's. Whether that changed
    /// what is drawn.
    fn dress(&mut self, s: &mut Snapshot) -> bool {
        let now = (crate::prefs::theme_id(), crate::art_choice::rev());
        if self.dressed.as_ref() == Some(&now) {
            return false;
        }
        let art = crate::art_choice::chosen();
        let was = crate::art_choice::bad();
        let dir = crate::settings::dir().unwrap_or_default();
        // One chosen since (settings put back, say) that was not in use at the start.
        if s.looks.more && s.looks.theme(&now.0).is_none() {
            crate::looks::add_used(Arc::make_mut(&mut s.looks), &dir, &now.0);
        }
        let look = crate::looks::dress(&s.looks, &now.0, art.as_deref(), &dir);
        self.dressed = Some(now);
        if s.looks.dressed.as_ref() == Some(&look) {
            return was != crate::art_choice::bad();
        }
        Arc::make_mut(&mut s.looks).dressed = Some(look);
        true
    }

    /// The playing song changed: its listen starts. Reads the file's tags for the scrobble's
    /// names, so it runs here, never on the UI's thread.
    fn listen_to(&mut self, s: &mut Snapshot, fresh: bool) {
        // Preview clips are never plays.
        let clip = crate::preview::holding();
        let sc = self.scrob.as_mut().filter(|_| !clip);
        crate::cue_tracks::follow(s, sc, now_unix() as u64);
        if clip {
            return;
        }
        let Some(r) = s.now_id.and_then(|id| s.song(id)) else {
            return;
        };
        let length_s = cinder_ui::song_lists::dur_secs(&r.dur).unwrap_or(0);
        if fresh {
            self.listen.restart_track(&s.uri, length_s);
        } else {
            self.listen.set_track(&s.uri, length_s);
        }
        // A file with a sheet is scrobbled a CUE track at a time, above.
        let Some(sc) = self.scrob.as_mut().filter(|_| s.cue.is_none()) else {
            return;
        };
        let names = cinder_core::lyrics::scrobble_names;
        let (artist, title) = names(&s.uri, &r.artist, &r.album_artist, &r.title);
        let album = crate::pages::find_album(s, r.album_id, &r.art);
        let track = cinder_core::scrobble::Track {
            artist,
            album: album.map_or(String::new(), |a| a.name.clone()),
            title,
            track_no: r.track.max(0) as u32,
            length_s,
        };
        if fresh {
            sc.restart_track(track, now_unix() as u64);
        } else if !sc.is_current(&track) {
            sc.set_track(track, now_unix() as u64);
        }
    }

    fn want(&mut self, s: &Snapshot, w: Want) {
        self.wanted[w.slot.index()] = Some(w);
        match &self.covers {
            Some(tx) => drop(tx.send((w, small_cover(s, w.song)))),
            None => self.wants.push(w),
        }
    }
}

/// The key the small cover of a big cover's `song` is cached under: its album's, or a photo's or
/// playlist picture's own (their ids are under zero).
fn small_cover(s: &Snapshot, song: i64) -> Option<u64> {
    if song < 0 {
        let key = covers::photo_grid_key(song).or_else(|| crate::playlist_picture::grid_key(song));
        return key.map(|k| k.2);
    }
    s.album_art.get(&s.song(song)?.album_id).copied()
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn run(rx: Receiver<Cmd>, out: Arc<Mutex<Arc<Snapshot>>>, mut own: Own) {
    let mut s = Snapshot::default();
    while let Ok(c) = rx.recv() {
        let mut changed = apply(&mut s, &mut own, c);
        // Drain whatever else is queued before publishing, so a burst costs one snapshot.
        while let Ok(c) = rx.try_recv() {
            changed |= apply(&mut s, &mut own, c);
        }
        // A paused player reports the same position every second: nothing to draw.
        if changed {
            publish(&mut s, &out);
        }
        // After the publish: a tape takes a second to read, and the song must not wait for it.
        // ponytail: other commands do wait that second; its own thread if that shows.
        let drive = std::path::Path::new(cinder_core::art_drive::CONTENTS);
        let art = own.art.follow(drive, crate::art_choice::wanted(&s), &s.uri);
        if own.dress(&mut s) | art {
            publish(&mut s, &out);
        }
    }
}

fn publish(s: &mut Snapshot, out: &Mutex<Arc<Snapshot>>) {
    s.version += 1;
    *out.lock().unwrap() = Arc::new(s.clone());
}

/// Say that settings have stopped saving, once; whether there was that to say.
fn say_unsaved(s: &mut Snapshot) -> bool {
    let news = crate::settings::unsaved_news();
    if let Some(words) = news {
        s.say = (s.say.0 + 1, words.into());
    }
    news.is_some()
}

/// Something the listener made was written, or was not: the words for it, if there are any.
fn say_kept(s: &mut Snapshot, done: std::io::Result<()>, words: Option<&'static str>) -> bool {
    let words = match done {
        Ok(()) => words,
        // It waits for the drive, which is no news while a computer has it.
        Err(_) if cinder_core::remote::usb_held() => None,
        Err(_) => Some(cinder_ui::i18n::text(
            "Not saved: the storage is busy or full",
        )),
    };
    if let Some(w) = words {
        s.say = (s.say.0 + 1, w.into());
    }
    words.is_some()
}

fn save_likes(s: &Snapshot, own: &mut Own) -> std::io::Result<()> {
    let song = |id| crate::likes_import::song(&s.library, &s.files, id);
    let done = cinder_core::liked::save(cinder_core::liked::PATHS, &s.liked, song);
    let first = !std::mem::replace(&mut own.unsaved.likes, done.is_err());
    if let (true, Err(e)) = (first, &done) {
        eprintln!("cinder-app5: likes not written, will retry: {e}");
    }
    done
}

/// Returns whether anything the UI shows changed.
fn apply(s: &mut Snapshot, own: &mut Own, c: Cmd) -> bool {
    match c {
        Cmd::Position {
            cur_ms,
            total_ms,
            playing,
        } => {
            let was = (s.playing, s.progress, s.elapsed.clone());
            s.playing = playing;
            s.place(cur_ms, total_ms);
            let cue = crate::cue_tracks::follow(s, own.scrob.as_mut(), now_unix() as u64);
            return cue || was != (s.playing, s.progress, s.elapsed.clone());
        }
        Cmd::Playing(playing) => {
            let changed = playing != s.playing;
            if changed && s.pos_at.is_some() {
                // The time since the last report counts up to here, and from here.
                (s.pos_ms, s.pos_at) = (s.now_ms() as i32, Some(std::time::Instant::now()));
            }
            s.playing = playing;
            return changed;
        }
        Cmd::Seek(ms) => {
            s.place(ms, s.total_ms);
            let cue = crate::cue_tracks::follow(s, own.scrob.as_mut(), now_unix() as u64);
            return cue || s.total_ms > 0;
        }
        Cmd::Clock(t) => {
            let changed = t != s.clock;
            s.clock = t;
            return changed;
        }
        Cmd::Rescan(on) => return std::mem::replace(&mut s.rescan, on) != on,
        Cmd::Battery(p) => {
            let changed = p != s.battery;
            s.battery = p;
            return changed;
        }
        Cmd::NowPlaying {
            uri,
            progress,
            playing,
            battery,
        } => {
            if uri != s.uri {
                s.change_file(uri);
                own.named(s);
                s.place_from_library(0);
                own.listen_to(s, false);
            }
            s.progress = progress;
            s.playing = playing;
            s.battery = battery;
        }
        Cmd::Delete(paths, title) => {
            let words = crate::delete::run(&paths, &title, &cinder_ui::delete::ROOTS);
            s.say = (s.say.0 + 1, words);
        }
        Cmd::Like(id) => {
            let liked = Arc::make_mut(&mut s.liked);
            let on = !liked.remove(&id);
            if on {
                liked.insert(id);
            }
            let done = save_likes(s, own);
            own.unsaved.settle();
            if s.lib == LoadState::Loading || done.is_err() {
                if let Some(path) = s.files.path.get(&id) {
                    own.late.liked.insert(path.clone(), on);
                }
            }
            say_kept(s, done, None);
        }
        Cmd::Rate(id, stars) => {
            let st = cinder_ui::model::TrackStat {
                rating: stars,
                ..s.stat(id)
            };
            Arc::make_mut(&mut s.rated).insert(id, st);
            // The store is read again each time, so a rating never writes over a newer file.
            if let Some(path) = s.files.path.get(&id).cloned() {
                let mut store = own.unsaved.stats(cinder_core::stats::PATH);
                store.rate(&path, stars);
                let done = own.unsaved.keep_stats(store);
                own.unsaved.settle();
                if s.lib == LoadState::Loading || done.is_err() {
                    own.late.stars.insert(path, stars);
                }
                say_kept(s, done, None);
            }
        }
        Cmd::List(e) => {
            let words = crate::lists::apply(&mut own.store, s, e);
            // The library being built read the files before this edit.
            own.reread |= s.lib == LoadState::Loading;
            // A picture just chosen for a cover has no thumbnail yet.
            let fresh: Vec<_> = crate::playlist_picture::all()
                .into_iter()
                .filter(|(key, _)| !s.thumbs.contains_key(key))
                .collect();
            covers::pictures(fresh, own.tx.clone(), own.alive.clone());
            crate::smart::refresh(s, &own.views);
            if !words.is_empty() {
                s.say = (s.say.0 + 1, words);
            }
        }
        Cmd::Themes(dir) => {
            let tx = own.tx.clone();
            // A drive full of themes takes seconds to judge; playing and tapping do not wait.
            std::thread::spawn(move || {
                let l = crate::looks::read(&dir);
                crate::looks::write_verdicts(&dir, &l);
                let _ = tx.send(Cmd::Listed(Box::new(l)));
            });
            return false;
        }
        Cmd::Pictures => {
            let tx = own.tx.clone();
            // A slow card takes seconds to list; playing and tapping do not wait.
            std::thread::spawn(move || {
                let _ = tx.send(Cmd::PicturesListed(cinder_core::playlist_pictures::list()));
            });
            return false;
        }
        Cmd::PicturesListed(found) => s.pictures = (s.pictures.0 + 1, Arc::new(found)),
        Cmd::Listed(mut l) => {
            l.user_font = s.looks.user_font.clone();
            l.dressed = s.looks.dressed.clone();
            if *l == *s.looks {
                return false;
            }
            own.dressed = None;
            s.looks = Arc::new(*l);
        }
        Cmd::Looks(dir) => {
            let mut l = crate::looks::read_used(&dir, &crate::prefs::themes_used());
            l.user_font = crate::looks::user_font(&dir, s.looks.user_font.as_ref());
            // Its files may have changed under the same names.
            own.dressed = None;
            l.dressed = s.looks.dressed.clone();
            if l == *s.looks {
                return false;
            }
            s.looks = Arc::new(l);
        }
        // `run` does it.
        Cmd::Dress => return false,
        Cmd::ReloadMoods => crate::moods::refresh(s, own.tx.clone()),
        Cmd::Moods(rev, data) => {
            if rev != s.mood_rev {
                return false;
            }
            s.moods = data;
            s.mood_rev += 1;
        }
        Cmd::Similar(id) => crate::moods::query(s, id),
        Cmd::Playlists => {
            if s.lib != LoadState::Ready {
                own.reread = true;
                return false;
            }
            crate::moods::refresh(s, own.tx.clone());
            crate::lists::reread(&mut own.store, s, &own.path);
            crate::smart::refresh(s, &own.views);
        }
        Cmd::View(v, old) => {
            let saved = crate::smart::save(std::path::Path::new(crate::smart::PATH), v, old);
            let words = match saved {
                Ok((all, name)) => {
                    own.views = all;
                    crate::smart::refresh(s, &own.views);
                    cinder_ui::ui_format!("Saved as {name}", name = name)
                }
                Err(e) => {
                    eprintln!("cinder-app5: smart playlist: {e}");
                    cinder_ui::i18n::text("Not saved: the storage is busy or full").to_string()
                }
            };
            s.say = (s.say.0 + 1, words);
        }
        Cmd::Resume(seq, pos, shelf) => {
            let paths = crate::resume::paths::Reader::new(&s.files);
            let (src, parked) = crate::shelf::decode(&shelf, &paths);
            // Upgrade any complete lists. The others keep their original text.
            let can_save = parked.iter().any(|p| p.original.is_none());
            let mut saved = paths.read(&seq, &pos);
            let songs = saved.list.len();
            saved.fit(&s.files);
            // The screen says what ▶ will play.
            if let Some(path) = saved
                .list
                .get(saved.idx)
                .and_then(|id| s.files.path.get(id))
            {
                // A live restore replaces a loaded queue too, even on the same song at a
                // different position. The first Play can report this very URI again.
                let path = path.clone();
                s.change_file(path);
                s.playing = false;
                own.named(s);
                s.place_from_library(saved.pos_ms);
                own.listen_to(s, false);
            }
            let mut q = own.queue.lock().unwrap();
            q.src = src.filter(|_| !saved.list.is_empty());
            q.keep = q.src.is_some() && crate::shelf::keeps(&shelf);
            q.parked = parked;
            if can_save {
                q.shelf_rev += 1;
            }
            if songs > 0 {
                let short = saved.list.len() < songs;
                q.restore(saved);
                q.short = short.then_some(q.rev);
            }
        }
        Cmd::Persist => {
            crate::persist::write_pending();
            return false;
        }
        Cmd::Write(path, body, words) => {
            let done = crate::unsaved::write(path, body);
            own.unsaved.settle();
            return say_kept(s, done, words);
        }
        Cmd::Scrobble(path, client) => {
            cinder_core::scrobble::Scrobbler::reopen(&mut own.scrob, path, client);
            s.cue_at = None; // it has not heard of the CUE track that plays
            own.listen_to(s, false);
            return false;
        }
        Cmd::Handoff { uri, fresh } => {
            if uri != s.uri {
                s.change_file(uri);
                s.place_from_library(0);
            }
            own.named(s);
            own.listen_to(s, fresh);
        }
        Cmd::Listen(playing, ms) => {
            if crate::preview::holding() {
                return false;
            }
            if let Some(sc) = own.scrob.as_mut() {
                sc.tick_ms(playing, ms);
            }
            let Some(path) = own.listen.tick_ms(playing, ms).map(str::to_string) else {
                return false;
            };
            let mut store = own.unsaved.stats(cinder_core::stats::PATH);
            let st = store.count_play(&path, now_unix());
            // Nothing the listener did, so nothing is said: it waits.
            let _ = own.unsaved.keep_stats(store);
            own.unsaved.settle();
            if let Some(id) = s.files.id.get(&path).copied() {
                Arc::make_mut(&mut s.rated).insert(id, st);
            }
        }
        Cmd::Phone(action) => {
            crate::phone::run(action);
            return false;
        }
        Cmd::Save(w) => {
            w.write();
            return say_unsaved(s);
        }
        Cmd::SaveAgain => {
            crate::settings::save_again();
            own.unsaved.again();
            if own.unsaved.likes {
                let _ = save_likes(s, own);
            }
            own.unsaved.settle();
            if s.lib != LoadState::Loading {
                own.forget_late();
            }
            return say_unsaved(s);
        }
        Cmd::Flush(done) => {
            let changed = apply(s, own, Cmd::SaveAgain);
            let _ = done.send(());
            return changed;
        }
        Cmd::IgnoreThe(on) => {
            if s.library.ignore_the == on {
                return false;
            }
            let lib = Arc::make_mut(&mut s.library);
            lib.ignore_the = on;
            lib.prepare_order();
        }
        Cmd::BookFolders(on) => {
            if s.library.book_folders.is_some() == on {
                return false;
            }
            Arc::make_mut(&mut s.library).show_book_folders(on);
        }
        Cmd::Want(w) => {
            own.want(s, w);
            return false;
        }
        Cmd::Fetched(crate::fetch::Fetched::Lyrics(path)) => {
            // Only while it is still the song playing: its words show now, not at its next start.
            if path != s.uri {
                return false;
            }
            s.lyrics = cinder_core::lyrics::load_for(&s.uri).map(Arc::new);
        }
        Cmd::Fetched(crate::fetch::Fetched::Cover(song)) => {
            let again: Vec<Want> = own
                .wanted
                .iter()
                .flatten()
                .filter(|w| w.song == song)
                .copied()
                .collect();
            for w in again {
                own.want(s, w);
            }
            return false;
        }
        Cmd::Cover(w, img) => {
            s.covers[w.slot.index()] = Some((w, img));
        }
        Cmd::Thumbs(some) => Arc::make_mut(&mut s.thumbs).extend(some),
        Cmd::Photos(found, thumbs) => {
            crate::artist_photo::install(found);
            let shown = thumbs
                .into_iter()
                .filter(|(name, _)| crate::artist_photo::shown(name).is_some())
                .map(|(name, img)| (cinder_ui::lib5::artist_photo_key(&name), img));
            Arc::make_mut(&mut s.thumbs).extend(shown);
        }
        Cmd::HidePhoto(name, hide) => {
            crate::artist_photo::set_hidden(&name, hide);
            let key = cinder_ui::lib5::artist_photo_key(&name);
            // Showing again reads the 48 px from the art cache (a file read, not a decode).
            let back = crate::artist_photo::shown(&name)
                .and_then(|p| cinder_core::artist_photos::load(&p));
            let (thumbs, grid) = (Arc::make_mut(&mut s.thumbs), Arc::make_mut(&mut s.grid));
            grid.remove(&key);
            match back {
                Some(img) => drop(thumbs.insert(key, Arc::new(img))),
                None => drop(thumbs.remove(&key)),
            }
        }
        Cmd::GridKeys(k) => {
            s.album_art = Arc::new(k.iter().map(|(&id, &(_, key))| (id, key)).collect());
            own.grid_keys = k;
        }
        Cmd::GridWant(albums, edge) => {
            if (albums == own.grid_want && edge == s.grid_edge) || own.path.is_empty() {
                return false;
            }
            let keys = &own.grid_keys;
            let albums_k = albums
                .iter()
                .filter_map(|a| {
                    keys.get(a)
                        .map(|&(s, k)| (*a, s, k))
                        .or_else(|| crate::covers::photo_grid_key(*a))
                        .or_else(|| crate::playlist_picture::grid_key(*a))
                })
                .collect();
            let tx = own
                .grid
                .get_or_insert_with(|| covers::grid(own.path.clone(), own.tx.clone()));
            drop(tx.send(covers::GridWant {
                albums: albums_k,
                edge,
            }));
            own.grid_want = albums;
            if edge != s.grid_edge {
                (s.grid, s.grid_edge) = (Default::default(), edge);
            } else {
                Arc::make_mut(&mut s.grid).retain(|a, _| own.grid_want.contains(a));
            }
        }
        Cmd::Grid(edge, some) => {
            if edge != s.grid_edge {
                return false;
            }
            let want = &own.grid_want;
            Arc::make_mut(&mut s.grid).extend(some.into_iter().filter(|(a, _)| want.contains(a)));
        }
        Cmd::StartCovers => {
            if !std::mem::replace(&mut own.ready, true) {
                own.thumbs();
            }
            return false;
        }
        Cmd::Info(id) => s.info = Some(Arc::new((id, crate::pages::facts(s, id)))),
        Cmd::Extra(k) => {
            // A smart playlist is worked out again each time it is opened.
            if matches!(k, crate::pages::Kind::Playlist(id) if cinder_ui::views::is_smart_id(id)) {
                crate::smart::refresh(s, &own.views);
            }
            let e = crate::pages::extra(s, &own.store, &k);
            s.extra = Some(Arc::new((k, e)));
        }
        Cmd::LibLoading => {
            // A reopen follows USB storage, where a skin or a tape may have been changed.
            own.art.look_again(s.lib == LoadState::Ready);
            s.lib = LoadState::Loading;
            s.mood_rev += 1;
            s.moods = Default::default();
            s.related = Default::default();
        }
        // A failed reopen keeps the library already shown; v0.4 blanked it only on the first open.
        Cmd::Library(Ok(mut b)) => {
            own.art.look_again(false);
            let stars = own.late.apply(&b.files, &mut b.liked);
            own.unsaved.likes |= !b.likes_saved;
            own.unsaved.settle();
            own.forget_late();
            s.library_rev += 1;
            s.album_art = Default::default();
            let old = (&*s.files, &s.library.songs[..]);
            let moves = Moves::between(old, (&b.files, &b.library.songs));
            let keys = crate::resume::paths::Keys::new(&b.files);
            let songs = &b.library.songs;
            let pins = crate::shelf::follow(&keys, &b.files, songs, moves.as_ref());
            {
                let mut q = own.queue.lock().unwrap();
                q.file_keys = keys;
                if let Some(m) = &moves {
                    q.renumber(m);
                }
            }
            if moves.is_some() {
                eprintln!("cinder-app5: the library was renumbered: Up Next and the pins follow");
            }
            for w in pins {
                // Behind the writes already waiting, as `named` does.
                let _ = own.tx.send(Cmd::Save(w));
            }
            s.library = b.library;
            s.files = b.files;
            crate::moods::refresh(s, own.tx.clone());
            s.liked = Arc::new(b.liked);
            s.playlists = Arc::new(b.playlists);
            own.store = b.store;
            own.path = b.path;
            // A reload decodes with the new store's ids: what was decoded stays until it is asked
            // for again.
            own.covers = Some(covers::start(own.path.clone(), own.tx.clone()));
            (own.grid, own.grid_want) = (None, Vec::new());
            s.grid = Default::default();
            for w in std::mem::take(&mut own.wants) {
                own.want(s, w);
            }
            own.thumbs();
            s.rated = Default::default();
            for (id, rating) in stars {
                let st = cinder_ui::model::TrackStat {
                    rating,
                    ..s.stat(id)
                };
                Arc::make_mut(&mut s.rated).insert(id, st);
            }
            s.lib = LoadState::Ready;
            if std::mem::take(&mut own.reread) {
                crate::lists::reread(&mut own.store, s, &own.path);
            }
            own.views = crate::smart::load(std::path::Path::new(crate::smart::PATH));
            crate::smart::refresh(s, &own.views);
            own.named(s);
            own.listen_to(s, false);
        }
        Cmd::Library(Err(rc)) => {
            own.late = Default::default();
            s.lib = LoadState::Failed(rc);
        }
        #[cfg(test)]
        Cmd::Sleep(ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
    }
    true
}

#[test]
fn reading_the_folders_brings_the_listeners_font() {
    let dir = std::env::temp_dir().join(format!("app5-userfont-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = include_bytes!("../../cinder-ui/assets/fonts/HankenGrotesk-Bold.ttf");
    std::fs::write(dir.join("cinder_font.ttf"), font).unwrap();
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot::default();
    assert!(apply(&mut s, &mut own, Cmd::Looks(dir.clone())));
    assert!(s.looks.user_font.is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restoring_over_a_loaded_song_names_the_saved_track_before_play() {
    let _turn = crate::settings::fresh();
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot {
        library: Arc::new(cinder_ui::Library::sample()),
        ..Snapshot::default()
    };
    let row = &s.library.songs[0];
    let (id, title) = (row.object_id, row.title.clone());
    let path = "/music/restored.flac".to_string();
    s.files = Arc::new(Files {
        id: [(path.clone(), id)].into(),
        path: [(id, path.clone())].into(),
        song: rows_of(&s.library),
        ..Default::default()
    });
    s.uri = "/music/old.flac".into();
    s.place(45_000, 120_000);
    let restore = |ms| {
        Cmd::Resume(
            format!("ctx={id}"),
            crate::resume::encode_pos(id, ms),
            String::new(),
        )
    };
    assert!(apply(&mut s, &mut own, restore(9_000)));
    assert_eq!(s.uri, path);
    assert_eq!(s.title, title);
    assert_eq!(s.now_id, own.queue.lock().unwrap().now());
    assert_eq!(s.elapsed, "0:09");
    assert!(!s.playing);
    assert!(apply(&mut s, &mut own, restore(3_000)));
    assert_eq!(s.elapsed, "0:03");
    // A rescan can leave a valid file without a duration.
    Arc::make_mut(&mut s.library).songs[0].dur.clear();
    apply(&mut s, &mut own, restore(0));
    assert!(s.elapsed.is_empty() && s.remaining.is_empty());
    assert_eq!((s.pos_ms, s.total_ms), (0, 0));
}

/// A restart in the middle of a one-file album named the file, and the first Play reports that same
/// file: its sheet was never read, so ▷ left the album and no track of it was scrobbled.
#[test]
fn a_restored_one_file_album_is_at_its_track() {
    let _turn = crate::settings::fresh();
    let dir = std::env::temp_dir().join(format!("app5-cue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sheet =
        "FILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  \
                 TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 01 01:00:00\n";
    std::fs::write(dir.join("a.cue"), sheet).unwrap();
    let path = dir.join("a.flac").to_str().unwrap().to_string();
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot {
        library: Arc::new(cinder_ui::Library::sample()),
        ..Snapshot::default()
    };
    let id = s.library.songs[0].object_id;
    Arc::make_mut(&mut s.library).songs[0].dur = "3:00".into();
    s.files = Arc::new(Files {
        id: [(path.clone(), id)].into(),
        path: [(id, path)].into(),
        song: rows_of(&s.library),
        ..Default::default()
    });
    let pos = crate::resume::encode_pos(id, 70_000);
    let restore = Cmd::Resume(format!("ctx={id}"), pos, String::new());
    apply(&mut s, &mut own, restore);
    assert_eq!((s.title.as_str(), s.cue_at), ("Two", Some(1)));
    // The scrobbler comes after the queue: it is told of the track all the same.
    let log = dir.join("log").to_str().unwrap().to_string();
    apply(&mut s, &mut own, Cmd::Scrobble(log, "t".into()));
    own.scrob.as_mut().unwrap().tick_ms(true, 61_000);
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert!(log.contains("\tTwo\t"), "{log}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A restart: the playing list is still a kept one, and so are the cards.
#[test]
fn a_restored_list_is_still_kept() {
    let _turn = crate::settings::fresh();
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot {
        files: Arc::new(Files {
            path: (1..=3).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        }),
        ..Snapshot::default()
    };
    let shelf = "now=album|1|A\nkept=1\n\nplace=artist|B\nkept=1\nctx=3\nidx=0\n";
    let restore = Cmd::Resume("ctx=1,2".into(), String::new(), shelf.into());
    apply(&mut s, &mut own, restore);
    let q = own.queue.lock().unwrap();
    assert!(q.keep && q.parked[0].keep);
}

/// A play the full drive refused is still written after USB storage, which opens the log again.
#[test]
fn a_play_that_waits_outlives_the_log_being_opened_again() {
    let _turn = crate::settings::fresh();
    let dir = std::env::temp_dir().join(format!("app5-scrob-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log = dir.join("log");
    let open = || Cmd::Scrobble(log.to_str().unwrap().to_string(), "t".into());
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot::default();
    let play = |own: &mut Own, title: &str| {
        let sc = own.scrob.as_mut().unwrap();
        sc.restart_track(
            cinder_core::scrobble::Track {
                title: title.into(),
                length_s: 100,
                ..Default::default()
            },
            2_000_000_000,
        );
        sc.tick_ms(true, 60_000);
    };
    apply(&mut s, &mut own, open());
    play(&mut own, "Refused"); // the folder is not there
    std::fs::create_dir_all(&dir).unwrap();
    apply(&mut s, &mut own, open());
    play(&mut own, "Next");
    let body = std::fs::read_to_string(&log).unwrap();
    assert!(
        body.contains("\tRefused\t") && body.contains("\tNext\t"),
        "{body}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Preview clip is named on screen but never timed, counted or scrobbled; the song kept from it
/// is timed from zero.
#[test]
fn an_audiobook_chapter_is_named_from_its_tags_and_is_no_song() {
    let library = Arc::new(cinder_ui::Library::sample());
    let (chapter, uri) = (&library.books[1].chapters[0], &library.books[1].paths[0]);
    let mut files = Files::default();
    files.id.insert(uri.clone(), chapter.object_id);
    let mut s = Snapshot {
        library: library.clone(),
        files: Arc::new(files),
        uri: uri.clone(),
        ..Snapshot::default()
    };
    name_playing(&mut s);
    assert_eq!(
        (&s.title, &s.artist, &s.art),
        (&chapter.title, &chapter.artist, &chapter.art)
    );
    assert!(s.song(chapter.object_id).is_none(), "never scrobbled");
    let moment = crate::shelf::Place::Moment(chapter.object_id, 5_000);
    assert_eq!(moment.name(&s), chapter.title, "a pin of it is not gone");
}

#[test]
fn preview_clips_are_not_plays() {
    let _one = crate::tests::SERIAL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::preview::reset();
    let mut own = Own::new(channel().0, Default::default());
    let mut s = Snapshot {
        library: Arc::new(cinder_ui::Library::sample()),
        ..Snapshot::default()
    };
    let id = s.library.songs[0].object_id;
    let path = "/music/clip.flac".to_string();
    s.library = {
        let mut lib = (*s.library).clone();
        lib.songs[0].dur = "3:00".into();
        Arc::new(lib)
    };
    s.files = Arc::new(Files {
        id: [(path.clone(), id)].into(),
        path: [(id, path.clone())].into(),
        song: rows_of(&s.library),
        ..Default::default()
    });
    let cand = crate::preview::Candidate {
        id,
        occurrence: 0,
        uri: path.clone(),
        plan: cinder_ui::zappin::plan(Some(180_000), None, 4_000),
        duration_ms: Some(180_000),
    };
    crate::preview::with(|e| e.start(4_000, vec![cand]));
    let now = |uri: &str| Cmd::NowPlaying {
        uri: uri.into(),
        progress: 0.0,
        playing: true,
        battery: 50,
    };
    apply(&mut s, &mut own, now(&path));
    assert_eq!(s.uri, path, "the clip shows on Now Playing");
    // However long the clips play, nothing is timed.
    assert!(!apply(&mut s, &mut own, Cmd::Listen(true, 3_600_000)));
    assert!(
        own.listen.tick_ms(true, 3_600_000).is_none(),
        "no listen was started"
    );
    // Kept: the song's own listen starts, and counts at its threshold.
    crate::preview::reset();
    apply(
        &mut s,
        &mut own,
        Cmd::Handoff {
            uri: path.clone(),
            fresh: true,
        },
    );
    assert_eq!(own.listen.tick_ms(true, 10_000), None);
    assert_eq!(own.listen.tick_ms(true, 90_000), Some(path.as_str()));
}
