//! Owned library view-model — the bridge between the library database (cinder-db, populated
//! by cinder-ffi on the device) and the pure-UI render functions. cinder-ui stays DB-free:
//! it only ever sees these owned rows, so host PNG preview and the device share one render
//! path. `Library::sample()` rebuilds the design demo data so the host preview is unchanged.

use crate::data;

/// One song row (Songs tab, queue, artist top-songs). `object_id` is the library key the
/// shell uses to actually start playback (Action::PlayIndex resolves through it). The trailing
/// fields are SORT KEYS for the Songs-tab SORT chip (album order / recently added / release
/// year) — they don't render, they only order. All default to 0 for host/sample data.
#[derive(Clone, Default)]
pub struct SongRow {
    pub title: String,
    pub artist: String,
    pub dur: String,
    pub art: String,
    pub object_id: i64,
    /// Sort keys (populated from the DB by the shell; 0 = unknown).
    pub album_id: i64,
    pub disc: i32,
    pub track: i32,
    pub added: i64, // addedtime — "recently added" sort
    pub year: i32,  // release year — "release year" sort (0 = unresolved)
    /// `genres.id` for the genre FILTER. An id, not a name: 3,463 tracks share 95 genres on the
    /// reference device, so a per-row string would be thousands of heap allocations to say one of
    /// 95 things. 0 = not resolved (host/sample data). Names come from `Library::genres`.
    pub genre_id: i64,
    /// SensMe channel membership, as the stock scanner computed it from the file's analysis tag
    /// (`cinder_db::SensMe::channels`). A BITMASK, not a list: a track is in one to three channels
    /// and 3,400 of these are two bytes each here against a `Vec` allocation each there. 0 = the
    /// track was never analysed, which is every track until a PC tool tags the library.
    ///
    /// Only `Library::channels` reads it — it is kept on the row so a rebuilt channel list cannot
    /// disagree with the tracks it was built from.
    pub sensme: u16,
    /// Hi-Res Audio, from the DB's own flag — the same one the Now Playing badge reads. A filter
    /// axis rather than a decoration: Sony has "Hi-Res only" and on the reference library it is
    /// the difference between 3,463 tracks and 1.
    pub is_hires: bool,
    /// The ALBUM artist, only when it differs from `artist` — empty otherwise, so the common row
    /// (a track by the artist its album is filed under) costs no allocation for it. Read through
    /// [`SongRow::group_artist`], never directly: that is the key the Artists tab groups on, and
    /// what shuffle-by-artist deals by, so a compilation is one group rather than one per guest.
    pub album_artist: String,
    /// The container, from the file's extension. A filter axis for saved views (5c), one byte.
    pub format: Format,
}

impl SongRow {
    /// The artist this track is FILED under: the album artist when the file has one, else the
    /// track artist. The same fallback `cinder-ffi` builds the Artists tab and the album groups
    /// with, so grouping by this can never disagree with what those screens show.
    pub fn group_artist(&self) -> &str {
        if self.album_artist.is_empty() {
            &self.artist
        } else {
            &self.album_artist
        }
    }
}

/// An audio container, from the file name's extension. What a saved view's FORMAT rule matches
/// on. The extension, not the codec: `.m4a` holds AAC or ALAC and nothing on this side can tell
/// which without opening the file, so the rule says "M4A" rather than claiming "AAC".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Other,
    Flac,
    Mp3,
    M4a,
    Wav,
    Dsd,
}

impl Format {
    /// Read the extension of `path`, case-blind. Anything unrecognised is `Other`.
    pub fn of_path(path: &str) -> Format {
        let ext = path.rsplit('.').next().unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "flac" => Format::Flac,
            "mp3" => Format::Mp3,
            "m4a" | "mp4" | "aac" => Format::M4a,
            "wav" => Format::Wav,
            "dsf" | "dff" => Format::Dsd,
            _ => Format::Other,
        }
    }
}

/// What Cinder knows about one track beyond its tags: the owner's rating and how often, and when
/// last, it was listened to. Kept by `cinder-ffi` in `/contents/cinder_stats.tsv`, keyed by PATH
/// (object ids are re-issued by every rescan), and handed to the UI keyed by object id in
/// [`Library::stats`]. See `docs/TRACK_DATA.md`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackStat {
    /// Stars, 0..=5. 0 is "not rated", which is not the same as one star.
    pub rating: u8,
    /// Listens, by the scrobbler's rule: half the track or four minutes, whichever comes first.
    pub plays: u32,
    /// Unix seconds of the last counted listen; 0 = never. `i64`, so it does not wrap in 2038.
    pub last_played: i64,
}

/// One album row (Albums tab, grouped under its artist).
#[derive(Clone, Default)]
pub struct AlbumRow {
    pub name: String,
    pub artist: String,
    pub year: String,
    pub tracks: u32,
    pub art: String,
    pub album_id: i64,
    /// "Recently added" sort key: the newest addedtime across the album's tracks (0 = unknown).
    pub added: i64,
    /// The album's tracks in play order (for the drill-in view). May be empty if not loaded.
    pub track_list: Vec<SongRow>,
    /// When the album is one long file (or several) with a CUE sheet beside it: the CUE tracks,
    /// which the album page lists in place of the files. Empty for every other album.
    pub cue: Vec<CueRow>,
}

/// One CUE track on an album page: which file of `track_list` holds it, and where it starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CueRow {
    pub file: usize,
    pub title: String,
    pub start_ms: i64,
    /// "4:31", like `SongRow::dur`.
    pub dur: String,
}

impl AlbumRow {
    /// How many rows the album page lists: its CUE tracks, or its files.
    pub fn rows(&self) -> usize {
        if self.cue.is_empty() {
            self.track_list.len()
        } else {
            self.cue.len()
        }
    }

    /// The file behind page row `r`, and where in it that row starts (0 for an ordinary track).
    pub fn row_file(&self, r: usize) -> Option<(&SongRow, i64)> {
        if self.cue.is_empty() {
            return self.track_list.get(r).map(|s| (s, 0));
        }
        let c = self.cue.get(r)?;
        self.track_list.get(c.file).map(|s| (s, c.start_ms))
    }
}

/// One entry in the genre filter picker: the id to filter by, its display name, and how many
/// tracks carry it — the count is what makes the picker useful rather than a wall of 95 words.
#[derive(Clone)]
pub struct GenreRow {
    pub id: i64,
    /// Already substituted for display: the DB's empty genre becomes "(No genre)". Confirmed real
    /// on the reference device — 482 of 3,463 tracks point at a genre row whose value is "".
    pub name: String,
    pub tracks: u32,
}

/// One SensMe channel, with its members.
///
/// `tracks` are INDICES into `Library::songs`, not copies of the rows. A track sits in one to three
/// channels, so copying would put two or three full `SongRow`s — four heap strings each — in the
/// library for every analysed track; the same reasoning that keeps `genre_id` an id rather than a
/// name. Every reader resolves through `lib.songs[i]`, and an index that does not resolve is
/// skipped rather than panicking, because the library is rebuilt whenever the store changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelRow {
    /// Sony's channel id, 0..=12 (`cinder_db::SENSME_CHANNELS`).
    pub id: u8,
    /// The channel's display name. `&'static str` because the names are a fixed table in
    /// `cinder-db`, not something the library carries per row.
    pub name: &'static str,
    /// Member tracks, as indices into `Library::songs`, in that list's order.
    pub tracks: Vec<u32>,
}

/// One directory in the FOLDER browse tree.
///
/// Sony has this and it is the only view that answers "where did this file actually come from" —
/// which on a player you fill over USB-MSC is a question that comes up constantly, especially for
/// anything the tag scanner filed under the wrong artist.
///
/// Flattened into `Library::folders` with index links rather than nested `Vec<FolderRow>` values:
/// the UI needs to walk UP as well as down, an owned tree cannot hold a parent pointer without
/// `Rc`, and every screen here is already an index into a flat list.
#[derive(Clone, Default)]
pub struct FolderRow {
    /// Absolute directory path (`/contents/Music/Artist/Album`). The row LABEL is `name`; this is
    /// what Track information shows and what makes two same-named folders distinguishable.
    pub path: String,
    /// Last path segment — what the row draws. For a storage root it is the mount point itself.
    pub name: String,
    /// Index into `Library::folders`, or `None` for a storage root.
    pub parent: Option<usize>,
    /// Child directories, already in display order.
    pub subdirs: Vec<usize>,
    /// Tracks sitting DIRECTLY in this directory, in filename order — which for a music folder is
    /// track order, and is the order the files are actually in on the volume.
    pub tracks: Vec<SongRow>,
    /// Tracks here AND in everything below. The row's count: a folder that holds only subfolders
    /// would otherwise read "0 tracks" while containing a whole discography.
    pub total: u32,
}

/// Albums grouped by artist (Albums tab section structure).
#[derive(Clone)]
pub struct ArtistGroup {
    pub artist: String,
    pub albums: Vec<AlbumRow>,
}

/// One artist row (Artists tab); `arts` are 1–2 art keys for the overlapping stack.
#[derive(Clone)]
pub struct ArtistRow {
    pub name: String,
    pub albums: u32,
    pub tracks: u32,
    /// Gradient seeds — the fallback when a cover has not been decoded yet.
    pub arts: Vec<String>,
    /// DB album ids behind `arts`, in the same order. The Artists tab used to draw only the
    /// gradients, which is why its rows looked wrong next to the Albums tab: covers live in
    /// `Library::thumbs` keyed by album id, and without the id there was nothing to look them up
    /// with. Empty for the host/sim sample data, which has no DB.
    pub album_ids: Vec<i64>,
}

/// One playlist row (Playlists tab). `id` is the DB container's `object_id` — the handle
/// `cinder-db::playlist_tracks` takes to resolve the member tracks in saved order. It is 0 for
/// the host/sim sample data, which has no DB behind it.
/// A picture on the drive a playlist can wear: its path, its name (the file stem) and a 48 px thumb.
#[derive(Clone)]
pub struct CoverPicture {
    pub path: String,
    pub name: String,
    pub thumb: crate::art::Image,
}

#[derive(Clone, Default)]
pub struct PlaylistRow {
    pub id: i64,
    pub name: String,
    pub tracks: u32,
    pub art: String,
    /// True for a playlist CINDER owns — one made on the device (or dropped into
    /// `/contents/cinder_playlists` from a PC), stored as an `.m3u8` file. False for one read out
    /// of Sony's MediaStore database, which this app can browse and play but must not write: that
    /// database is rebuilt by a rescan and its object ids are re-issued with it.
    ///
    /// The flag decides whether the page draws its edit bar, so it is not decoration — a row that
    /// claimed to be editable and was not would offer controls that silently do nothing.
    pub user: bool,
    /// Members in the user's saved order. Resolved once at library build, like `AlbumRow`'s, so
    /// the drill-in page is a pure view and needs no DB access per frame. `tracks` is the DB's own
    /// count and can legitimately exceed this when a member file no longer resolves.
    pub track_list: Vec<SongRow>,
    /// `glued[i]`: `track_list[i]` is glued to the member above it — the two always play together,
    /// in this order, however the playlist is shuffled (plan 1c). Empty = nothing glued.
    pub glued: Vec<bool>,
    /// True when this playlist's picture was CHOSEN — an `#EXTIMG:` line or a file dropped beside
    /// the `.m3u8` — rather than inherited from its first track.
    ///
    /// Only the page uses it, to say whether its cover can be put back to automatic. The row does
    /// not care: a cover is a cover to look at.
    pub cover_custom: bool,
    /// The album whose decoded cover this playlist DRAWS, or 0 for none.
    ///
    /// This is what makes playlist covers nearly free. A playlist's picture is almost always some
    /// track's album art — the automatic cover is its first member's, and picking one on the device
    /// means picking a member — and that art is already decoded, scaled and cached in
    /// [`Library::thumbs`]. So the row borrows it by id instead of decoding, storing or
    /// invalidating a second copy, and a cover that arrives from the background decoder appears on
    /// the playlist at the same moment it appears on the album.
    ///
    /// Only a cover that is a PICTURE FILE — an `#EXTIMG:` or a sidecar JPEG the owner synced — has
    /// no album behind it, and that is the one case [`Library::playlist_thumbs`] exists for.
    pub cover_album_id: i64,
    /// A SMART playlist: a saved view (`views::SavedView`), its members computed from the rules
    /// rather than stored. Not editable as a list — its page's EDIT opens the rules instead — and
    /// never offered by "Add to playlist". Its id is `views::smart_id`, far above any id Sony's
    /// database hands out.
    pub smart: bool,
    /// A smart playlist's rules in words ("4+ stars · Recent"), for its row and its page. Empty on
    /// every other kind.
    pub rules: String,
    /// Changed ON THE PLAYER since a PC tool last wrote the file: the `.m3u8` carries a
    /// `#CINDER-EDITED:` line (see `docs/PLAYLISTS.md`). Drawn as an EDITED tag on the row, so the
    /// owner can see which lists Flint has yet to take back.
    pub edited: bool,
    /// When it was last changed, unix seconds: that stamp, else the file's own time. None where
    /// there is no file (Sony's database, a smart playlist).
    pub edited_at: Option<i64>,
}

impl PlaylistRow {
    /// The newest edit first, the undated last; then by name.
    pub fn by_edited(&self, o: &Self) -> std::cmp::Ordering {
        let newest = o.edited_at.cmp(&self.edited_at);
        newest.then_with(|| crate::collate::cmp(&self.name, &o.name))
    }
}

/// Alphabetical ranks, computed once per library so the lists that re-sort EVERY FRAME compare
/// integers instead of folding strings. Measured 2026-09-15 on the 3,400-song bench library: the
/// folding comparator alone took Songs by TITLE from 27.8 to 268 us/frame and by ARTIST from 37 to
/// 577 — on the device that is milliseconds of every frame the tab is drawn.
///
/// Ranks are DENSE: names that compare equal share a rank, so "artist, then title" still breaks
/// ties on the title exactly as the comparator does. Built by [`Library::prepare_order`]; a
/// `Library` assembled by hand has none, and [`Library::ranks`] then says to sort with `collate`.
#[derive(Clone, Default)]
pub struct SortRanks {
    title: Vec<u32>,
    artist: Vec<u32>,
    album_name: Vec<u32>,
    /// The `ignore_the` the artist ranks were built under.
    ignore_the: bool,
}

impl SortRanks {
    /// Rank of song `i` by title.
    pub fn title(&self, i: usize) -> u32 {
        self.title[i]
    }
    /// Rank of song `i` by artist, under the setting the ranks were built with.
    pub fn artist(&self, i: usize) -> u32 {
        self.artist[i]
    }
    /// Rank of album `i` (an index into `albums_flat()`) by name.
    pub fn album_name(&self, i: usize) -> u32 {
        self.album_name[i]
    }

    fn build(lib: &Library) -> Self {
        let s = &lib.songs;
        let flat = lib.albums_flat();
        SortRanks {
            title: dense_ranks(s.len(), |a, b| {
                crate::collate::cmp(&s[a].title, &s[b].title)
            }),
            artist: dense_ranks(s.len(), |a, b| {
                crate::collate::cmp_artist(&s[a].artist, &s[b].artist, lib.ignore_the)
            }),
            album_name: dense_ranks(flat.len(), |a, b| {
                crate::collate::cmp(&flat[a].name, &flat[b].name)
            }),
            ignore_the: lib.ignore_the,
        }
    }
}

/// `out[i]` = position of element `i` in `cmp` order, with elements that compare Equal sharing one.
fn dense_ranks(n: usize, cmp: impl Fn(usize, usize) -> std::cmp::Ordering) -> Vec<u32> {
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| cmp(a, b));
    let mut out = vec![0u32; n];
    let mut rank = 0u32;
    for k in 0..idx.len() {
        if k > 0 && cmp(idx[k - 1], idx[k]) != std::cmp::Ordering::Equal {
            rank += 1;
        }
        out[idx[k]] = rank;
    }
    out
}

/// How one Library tab lays its items out. Chosen per tab with the header's view button and kept in
/// `cinder_settings.conf` (`lib_views`), so each tab opens the way it was left.
///
/// Not every tab offers every view — [`crate::library::views_for`] says which. A grid of songs
/// would be one cover repeated down a whole album, and a playlist has no second line worth a dense
/// row, so those two combinations do not exist rather than existing badly.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LibView {
    /// Cover, title and a second line — the rows Cinder has always drawn.
    #[default]
    List,
    /// Covers in a grid, four across, the name under each.
    Grid,
    /// Text only, one line per item: the most rows per screen, for scanning a big library.
    Compact,
}

impl LibView {
    /// The settings-file word. A word, not an index, so adding a fourth view later cannot shift
    /// what an existing file means.
    pub fn token(self) -> &'static str {
        match self {
            LibView::List => "list",
            LibView::Grid => "grid",
            LibView::Compact => "compact",
        }
    }

    pub fn from_token(s: &str) -> Option<LibView> {
        match s.trim() {
            "list" => Some(LibView::List),
            "grid" => Some(LibView::Grid),
            "compact" => Some(LibView::Compact),
            _ => None,
        }
    }

    /// What the toast says when a tap switches to this view.
    pub fn label(self) -> &'static str {
        match self {
            LibView::List => "List view",
            LibView::Grid => "Grid view",
            LibView::Compact => "Compact view",
        }
    }
}

/// One audiobook: a folder under `LEARNING` and its files, in play order.
///
/// The place the listener got to travels on the row (`chapter`, `pos_ms`, `finished`) so that the
/// screen, the tap and the label all read one thing. The shell fills it from its own file
/// (`cinder-ffi`'s `books` store); a book never started is chapter 0 at 0 ms.
#[derive(Clone, Default)]
pub struct BookRow {
    /// The last folder name.
    pub title: String,
    /// The folder above it when that is an author folder, else empty.
    pub author: String,
    /// The series the book's tags name (`series`, from its first chapter), else empty.
    pub series: String,
    /// Its number in that series as written (`"3"`, `"2.5"`), empty when the tag has none.
    pub series_part: String,
    /// The book's folder path: its key in the store.
    pub dir: String,
    /// The chapters, in play order.
    pub chapters: Vec<SongRow>,
    /// Each chapter's file path, parallel to `chapters`: the store remembers a chapter by path,
    /// because object ids are re-issued by every rescan.
    pub paths: Vec<String>,
    /// Index into `chapters` of the one to resume in.
    pub chapter: usize,
    /// Where in that chapter, in milliseconds.
    pub pos_ms: i64,
    /// Listened to the end; the next play starts again from the first chapter.
    pub finished: bool,
}

impl BookRow {
    /// The title as the list shows it: a book in a series is led by its number (`3. Title`).
    pub fn list_title(&self) -> String {
        if self.series.is_empty() || self.series_part.is_empty() {
            self.title.clone()
        } else {
            format!("{}. {}", self.series_part, self.title)
        }
    }

    /// Has the listener started it (and not finished)?
    pub fn in_progress(&self) -> bool {
        !self.finished && (self.chapter > 0 || self.pos_ms > 0)
    }

    /// The row's second line: where the listener is, or that they have not started / finished.
    pub fn progress_label(&self) -> String {
        let n = self.chapters.len();
        if self.finished {
            return format!("FINISHED \u{00b7} {n} CHAPTERS");
        }
        if !self.in_progress() {
            return format!("{n} CHAPTERS");
        }
        let secs = (self.pos_ms.max(0) / 1000) as u64;
        let t = if secs >= 3600 {
            format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        } else {
            format!("{}:{:02}", secs / 60, secs % 60)
        };
        format!("CH {} OF {n} \u{00b7} {t}", self.chapter + 1)
    }
}

/// The whole browsable library, as owned rows. Built once (from the DB on device, or the
/// sample constants on host) and held by `nav::App`.
#[derive(Clone, Default)]
pub struct Library {
    pub songs: Vec<SongRow>,
    pub album_groups: Vec<ArtistGroup>,
    pub artists: Vec<ArtistRow>,
    pub playlists: Vec<PlaylistRow>,
    /// Real cover thumbnails, keyed by `album_id`, pre-scaled to the 48x48 the list rows draw.
    ///
    /// Populated by the shell (cinder-ffi) from its on-disk art cache; empty on host/sample data
    /// and empty for any album whose cover hasn't been decoded yet. Rows fall back to the
    /// generated gradient when a key is missing, so this can fill in progressively while the
    /// background builder works through the library. Rendering stays pure: it only ever reads.
    ///
    /// Kept pre-scaled because decoding is what's expensive — 365 ms for one of these covers on
    /// device (they're 1425x1425 JPEGs embedded in the FLACs), which is why they cannot be
    /// resolved during a scroll.
    pub thumbs: std::collections::HashMap<i64, crate::art::Image>,
    /// Playlist COVERS, keyed by playlist id and pre-scaled the same way `thumbs` is.
    ///
    /// Its own map rather than a few more keys in `thumbs`: that one is keyed by `album_id`, and
    /// Sony's playlist container ids are drawn from the same positive number space as its album
    /// ids, so sharing the map would let a playlist and an album collide and swap pictures. The
    /// user's own playlists have NEGATIVE ids and would not collide, which is exactly the kind of
    /// "safe for half the rows" that gets found on a device six weeks later.
    ///
    /// Only playlists whose cover is a PICTURE FILE appear here — everything else borrows an
    /// album's cover through `PlaylistRow::cover_album_id`, which costs nothing. So this map is
    /// normally empty, and a playlist missing from it is the rule rather than a failure. Held at the
    /// grid's 96 px; the list and the page scale it down.
    pub playlist_thumbs: std::collections::HashMap<i64, crate::art::Image>,
    /// Pictures in the playlists folder, offered by the cover picker (`playlist_cover`).
    pub cover_pictures: Vec<CoverPicture>,
    /// Playlist id → the `cover_pictures` entry it uses, for the picker's mark.
    pub playlist_pictures: std::collections::HashMap<i64, usize>,
    /// Artist photos at the row thumbnail's 48 px, keyed by the artist's name exactly as the
    /// Artists tab shows it. From `cinder_artists/<name>.jpg` on the drive; usually empty.
    pub artist_photos: std::collections::HashMap<String, crate::art::Image>,
    /// Every genre that at least one track carries, with its count. Built once at library build.
    pub genres: Vec<GenreRow>,
    /// The ACTIVE genre filter: `Some(id)` hides every track that does not carry it.
    ///
    /// It lives on the LIBRARY rather than on `App` on purpose. `song_order`, `row_count`,
    /// `albums_build`, `az_present` and `content_h` all already take `&Library`, so putting it here
    /// means every one of them honours the filter with no signature change. Threading a filter
    /// argument through ten call sites is precisely how a hit test drifts out of step with a
    /// render, which is the bug this file's neighbours keep getting bitten by.
    pub filter_genre: Option<i64>,
    /// The other filter axis: show only Hi-Res tracks. Independent of the genre — the two AND
    /// together, so "Hi-Res jazz" is expressible and neither has to know about the other.
    pub filter_hires: bool,
    /// How many tracks carry the Hi-Res flag. Counted once at library build so the picker can
    /// label the row without sweeping every track each frame it is on screen.
    pub hires_tracks: u32,
    /// Settings ▸ Ignore "The" in artists. Artist names — the Artists tab, the Albums tab's artist
    /// groups, Songs by artist, and the rail letters of all three — sort as if a leading "The" were
    /// not there. On the LIBRARY for the reason `filter_genre` is: every ordering function already
    /// takes `&Library`. `App` owns the preference, copies it in, and calls `prepare_order`.
    pub ignore_the: bool,
    /// Precomputed alphabetical ranks (see [`SortRanks`]). Rebuilt by `prepare_order`; checked by
    /// `ranks()` before use, so a stale or missing table falls back to sorting with `collate`.
    pub ranks: SortRanks,
    /// The SensMe channels that have at least one member, in channel-id order. Empty when nothing
    /// in the library carries an analysis tag — which is the normal state until someone runs Flint
    /// or Sony's Music Center over their files, and is what the SensMe screen's empty state is for.
    pub channels: Vec<ChannelRow>,
    /// How many tracks carry any SensMe analysis at all. Counted once at library build: it is what
    /// "Shuffle all analysed" plays, and a track can be in three channels, so summing the channels
    /// would over-count it.
    pub sensme_tracks: u32,
    /// Each tab's layout, indexed by `library::Tab as usize` (Songs, Albums, Artists, Playlists).
    /// On the library for the reason `filter_genre` is: the layout decides every row's height, and
    /// the render, the hit test, the scroll range and the A-Z jump all already take `&Library`.
    /// `App` owns the preference and copies it in, as it does `ignore_the`.
    pub views: [LibView; 4],
    /// Settings ▸ Folders tab: a FOLDERS link at the end of the tab strip that opens the folder
    /// browser (#45). On the library because the strip's layout reads it. `App` owns it and copies it
    /// in, as it does `views`. Off by default.
    pub folders_tab: bool,
    /// 96x96 covers for the grid view, keyed by `album_id` like `thumbs`, but only for albums on or
    /// near the screen. The shell fills it from its art cache as the grid scrolls and drops what
    /// scrolled away ([`crate::library::GRID_COVERS_MAX`]), because every cover at this size would
    /// cost 27 KB each, and a 3,000-album library would hold 80 MB of them for a view you may never
    /// open. Empty on the host; a missing key draws the gradient, like `thumbs`.
    pub covers: std::collections::HashMap<i64, crate::art::Image>,
    /// The FOLDER tree, flattened. Built once at library build; `folder_roots` are the entries
    /// with no parent (one per storage volume that holds music).
    pub folders: Vec<FolderRow>,
    pub folder_roots: Vec<usize>,
    /// The audiobooks' folders are in `folders` too, from this one on ([`Library::show_book_folders`]).
    pub book_folders: Option<usize>,
    /// Ratings and play counts, keyed by object id. Only tracks that HAVE something are in it: an
    /// unrated, unplayed track is simply absent, and [`Library::stat`] answers the default.
    /// Filled by the shell from its store; empty on the host and in the sim until something is
    /// rated there.
    pub stats: std::collections::HashMap<i64, TrackStat>,
    /// The audiobooks — everything under `LEARNING`, kept out of every music list above. Sorted by
    /// author then title.
    pub books: Vec<BookRow>,
    /// What the Storage screen shows, folded once per build (`storage::summarise`).
    pub summary: crate::storage::Summary,
}

impl Library {
    /// The rating and plays of one track; the default (unrated, never played) when it has none.
    pub fn stat(&self, object_id: i64) -> TrackStat {
        self.stats.get(&object_id).copied().unwrap_or_default()
    }

    /// An album's rating: the mean of its RATED tracks, rounded to whole stars (half up), or None
    /// when none of them is rated. Derived rather than stored, so it can never disagree with the
    /// ratings it summarises — and an album with one five-star track and nine unrated ones reads
    /// five, which is what the owner said about the one track they rated.
    pub fn album_rating(&self, album: &AlbumRow) -> Option<u8> {
        let (sum, n) = album
            .track_list
            .iter()
            .map(|s| self.stat(s.object_id).rating)
            .filter(|r| *r > 0)
            .fold((0u32, 0u32), |(s, n), r| (s + r as u32, n + 1));
        (n > 0).then(|| ((sum * 2 + n) / (n * 2)).clamp(1, 5) as u8)
    }

    /// Does this row survive the active filter? The single predicate every filtered list asks.
    pub fn passes(&self, s: &SongRow) -> bool {
        if self.filter_hires && !s.is_hires {
            return false;
        }
        match self.filter_genre {
            None => true,
            Some(id) => s.genre_id == id,
        }
    }
    /// Is anything filtering at all? Cheaper than asking each axis at every call site, and it is
    /// the question `visible_songs` and the strip actually want.
    pub fn filtered(&self) -> bool {
        self.filter_genre.is_some() || self.filter_hires
    }
    /// How many tracks are visible under the active filter. Sort-independent, so `row_count` can
    /// answer without knowing which sort chip is selected.
    pub fn visible_songs(&self) -> usize {
        if !self.filtered() {
            return self.songs.len();
        }
        self.songs.iter().filter(|s| self.passes(s)).count()
    }
    /// The active filter's display name, for captions and the strip. `None` when nothing is
    /// filtered; the two axes compose with a middot when both are on.
    pub fn filter_name(&self) -> Option<String> {
        let genre = self
            .filter_genre
            .and_then(|id| self.genres.iter().find(|g| g.id == id))
            .map(|g| g.name.clone());
        match (genre, self.filter_hires) {
            (Some(g), false) => Some(g),
            (Some(g), true) => Some(format!("{g} · Hi-Res")),
            (None, true) => Some("Hi-Res".to_string()),
            (None, false) => None,
        }
    }

    /// Put the Artists tab and the Albums tab's artist groups in artist order under the current
    /// `ignore_the`. Stable, so albums keep their order inside a group. Called when a library
    /// arrives and whenever the setting changes — the lists themselves are built once.
    pub fn sort_artists(&mut self) {
        let ignore = self.ignore_the;
        self.artists
            .sort_by(|a, b| crate::collate::cmp_artist(&a.name, &b.name, ignore));
        self.album_groups
            .sort_by(|a, b| crate::collate::cmp_artist(&a.artist, &b.artist, ignore));
    }

    /// Everything the Library's orderings need, done once: the artist lists sorted under
    /// `ignore_the`, then the rank tables rebuilt to match. Called when a library arrives and when
    /// the setting changes — never per frame.
    pub fn prepare_order(&mut self) {
        self.sort_artists();
        self.ranks = SortRanks::build(self);
    }

    /// The rank tables, if they still describe this library: built for these songs and albums and
    /// under the current `ignore_the`. `None` means sort with `collate` directly (a hand-built
    /// library, or one changed since `prepare_order`).
    pub fn ranks(&self) -> Option<&SortRanks> {
        let r = &self.ranks;
        (r.title.len() == self.songs.len()
            && r.album_name.len() == self.album_count()
            && r.ignore_the == self.ignore_the)
            .then_some(r)
    }

    /// Total album count across all groups (for the header caption).
    pub fn album_count(&self) -> usize {
        self.album_groups.iter().map(|g| g.albums.len()).sum()
    }

    /// Flat list of albums in display order (Albums tab cursor indexes into this).
    pub fn albums_flat(&self) -> Vec<&AlbumRow> {
        self.album_groups
            .iter()
            .flat_map(|g| g.albums.iter())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
            && self.album_groups.is_empty()
            && self.artists.is_empty()
            && self.playlists.is_empty()
            && self.books.is_empty()
    }

    /// Audiobooks and no music: a player whose songs are all on an SD card that is out (#72).
    pub fn only_books(&self) -> bool {
        self.songs.is_empty() && !self.books.is_empty()
    }

    /// The design demo data (mirrors `data::` constants) so host preview is unchanged.
    pub fn sample() -> Self {
        let songs: Vec<SongRow> = data::SONGS
            .iter()
            .enumerate()
            .map(|(i, s)| SongRow {
                title: s.t.into(),
                artist: s.a.into(),
                dur: s.d.into(),
                art: s.art.into(),
                object_id: i as i64,
                // sample sort keys so the host preview's SORT chip visibly reorders
                album_id: (i / 3) as i64,
                disc: 1,
                track: (i % 3) as i32 + 1,
                added: 10_000 - i as i64,
                year: 1990 + (i as i32 * 3 % 30),
                // Two sample genres so the host preview's filter has something to do.
                genre_id: (i % 2) as i64 + 1,
                // A couple of Hi-Res rows so the host preview's Hi-Res filter is exercisable.
                is_hires: i % 5 == 0,
                // Sample SensMe membership, so the host preview draws a populated channel list.
                // Bit 0 is Sony's always-set one; the rest put each song in one of the four sample
                // channels below, and every third song in a second one.
                sensme: 1 | (1 << (i % 4 + 1)) | if i % 3 == 0 { 1 << 4 } else { 0 },
                album_artist: String::new(),
                // Mostly FLAC with some MP3, so a saved view's FORMAT rule has something to split.
                format: if i % 4 == 3 {
                    Format::Mp3
                } else {
                    Format::Flac
                },
            })
            .collect();
        let mut album_groups: Vec<ArtistGroup> = data::ALBUM_GROUPS
            .iter()
            .map(|g| ArtistGroup {
                artist: g.artist.into(),
                albums: g
                    .albums
                    .iter()
                    .map(|a| {
                        let year_num: i32 = a.y.parse().unwrap_or(0);
                        AlbumRow {
                            cue: Vec::new(),
                            name: a.n.into(),
                            artist: g.artist.into(),
                            year: a.y.into(),
                            tracks: a.k,
                            art: a.art.into(),
                            album_id: 0,
                            added: year_num as i64, // sample: newer albums sort first
                            // sample track list: synthesize a few rows so the drill-in preview works
                            track_list: (0..a.k.min(8))
                                .map(|i| SongRow {
                                    title: format!("{} — Track {}", a.n, i + 1),
                                    artist: g.artist.into(),
                                    dur: format!("{}:{:02}", 3 + (i % 3), (i * 17) % 60),
                                    art: a.art.into(),
                                    object_id: i as i64,
                                    disc: 1,
                                    track: i as i32 + 1,
                                    year: year_num,
                                    ..Default::default()
                                })
                                .collect(),
                        }
                    })
                    .collect(),
            })
            .collect();
        // Each album's songs its own: one number on two albums is one file on both.
        let albums = album_groups.iter_mut().flat_map(|g| &mut g.albums);
        for (n, t) in albums
            .enumerate()
            .flat_map(|(n, a)| a.track_list.iter_mut().map(move |t| (n, t)))
        {
            t.object_id += 1000 * n as i64;
        }
        let artists = data::ARTISTS
            .iter()
            .map(|a| ArtistRow {
                name: a.n.into(),
                albums: a.al,
                tracks: a.tr,
                arts: a.arts.iter().map(|s| s.to_string()).collect(),
                // Sample data has no DB behind it, so there are no ids to look covers up by —
                // the gradient fallback is the correct and only answer here.
                album_ids: Vec::new(),
            })
            .collect();
        // Sample members: the first `k` songs, cycled. The device builds these from the DB — this
        // only has to give the drill-in page something real to lay out in the host preview.
        let playlists = data::PLAYLISTS
            .iter()
            .enumerate()
            .map(|(pi, p)| PlaylistRow {
                glued: Vec::new(),
                id: pi as i64 + 1,
                name: p.n.into(),
                tracks: p.k,
                art: p.art.into(),
                // Sample data stands in for Sony's database rows on the host preview.
                user: false,
                cover_custom: false,
                cover_album_id: 0,
                smart: false,
                rules: String::new(),
                edited: false,
                edited_at: None,
                track_list: (0..p.k as usize)
                    .filter_map(|i| songs.get((i + pi) % songs.len().max(1)).cloned())
                    .collect(),
            })
            .collect();
        // Sample genres matching the ids the sample songs carry, so the host preview's picker and
        // filter are exercisable without a device.
        let genres = vec![
            GenreRow {
                id: 1,
                name: "Alternative".into(),
                tracks: songs.iter().filter(|s| s.genre_id == 1).count() as u32,
            },
            GenreRow {
                id: 2,
                name: "Electronic".into(),
                tracks: songs.iter().filter(|s| s.genre_id == 2).count() as u32,
            },
        ];
        let hires_tracks = songs.iter().filter(|s| s.is_hires).count() as u32;
        // The sample data has no paths behind it, so the host preview's folder tree is a small
        // hand-built one rather than a derived one — enough to exercise both row kinds.
        let folders = vec![
            FolderRow {
                path: "/contents/Music".into(),
                name: "/contents/Music".into(),
                parent: None,
                subdirs: vec![1, 2],
                tracks: Vec::new(),
                total: songs.len() as u32,
            },
            FolderRow {
                path: "/contents/Music/Hollow Pines".into(),
                name: "Hollow Pines".into(),
                parent: Some(0),
                subdirs: Vec::new(),
                tracks: songs.iter().take(4).cloned().collect(),
                total: 4,
            },
            FolderRow {
                path: "/contents/Music/Vesper Lane".into(),
                name: "Vesper Lane".into(),
                parent: Some(0),
                subdirs: Vec::new(),
                tracks: songs.iter().skip(4).cloned().collect(),
                total: songs.len().saturating_sub(4) as u32,
            },
        ];
        // (see the field's doc: one part-way, one not started)
        let sample_books = vec![
            BookRow {
                title: "Pronunciation Drills".into(),
                author: String::new(),
                dir: "/contents/LEARNING/Pronunciation Drills".into(),
                chapters: songs.iter().skip(2).take(4).cloned().collect(),
                paths: (1..=4)
                    .map(|i| format!("/contents/LEARNING/Pronunciation Drills/{i:02}.mp3"))
                    .collect(),
                ..Default::default()
            },
            BookRow {
                title: "The Dispossessed".into(),
                author: "Ursula K. Le Guin".into(),
                dir: "/contents/LEARNING/Ursula K. Le Guin/The Dispossessed".into(),
                chapters: songs.iter().take(6).cloned().collect(),
                paths: (1..=6)
                    .map(|i| {
                        format!("/contents/LEARNING/Ursula K. Le Guin/The Dispossessed/{i:02}.mp3")
                    })
                    .collect(),
                chapter: 2,
                pos_ms: 754_000,
                finished: false,
                ..Default::default()
            },
            BookRow {
                title: "The Left Hand of Darkness".into(),
                author: "Ursula K. Le Guin".into(),
                dir: "/contents/LEARNING/Ursula K. Le Guin/The Left Hand of Darkness".into(),
                chapters: songs.iter().take(6).cloned().collect(),
                paths: (1..=6)
                    .map(|i| {
                        format!("/contents/LEARNING/Ursula K. Le Guin/The Left Hand of Darkness/{i:02}.mp3")
                    })
                    .collect(),
                ..Default::default()
            },
        ];
        let mut lib = Library {
            songs,
            album_groups,
            artists,
            playlists,
            thumbs: Default::default(),
            playlist_thumbs: Default::default(),
            cover_pictures: Vec::new(),
            playlist_pictures: Default::default(),
            artist_photos: Default::default(),
            genres,
            filter_genre: None,
            filter_hires: false,
            ignore_the: false,
            ranks: SortRanks::default(),
            hires_tracks,
            folders,
            folder_roots: vec![0],
            book_folders: None,
            channels: Vec::new(),
            sensme_tracks: 0,
            views: Default::default(),
            folders_tab: false,
            covers: Default::default(),
            stats: Default::default(),
            // Two sample books so the Audiobooks screen has something to draw on the host: one
            // part-way through, one not started.
            books: sample_books,
            summary: crate::storage::Summary::sample(),
        };
        lib.prepare_order();
        lib.build_channels(&SAMPLE_CHANNELS);
        lib
    }

    /// Build [`Library::channels`] and [`Library::sensme_tracks`] from the per-song bitmasks.
    ///
    /// `names` is the channel table, handed in rather than known here: cinder-ui is DB-free by
    /// design, and the table is a reverse-engineering finding that lives with the akeys in
    /// `cinder_db::SENSME_CHANNELS`. One implementation for the shell and for [`Library::sample`],
    /// so the host preview cannot drift from the device.
    ///
    /// Empty channels are DROPPED. Sony's player has thirteen and a library will populate a
    /// handful; a list of thirteen rows where nine open onto nothing is a worse screen than a list
    /// of four that all play something.
    pub fn build_channels(&mut self, names: &[&'static str]) {
        self.channels.clear();
        self.sensme_tracks = self.songs.iter().filter(|s| s.sensme != 0).count() as u32;
        for (id, name) in names.iter().enumerate() {
            let bit = 1u16 << (id + 1);
            let tracks: Vec<u32> = self
                .songs
                .iter()
                .enumerate()
                .filter(|(_, s)| s.sensme & bit != 0)
                .map(|(i, _)| i as u32)
                .collect();
            if !tracks.is_empty() {
                self.channels.push(ChannelRow {
                    id: id as u8,
                    name,
                    tracks,
                });
            }
        }
    }

    /// Every analysed track, in library order — what "Shuffle all analysed" plays. A track in three
    /// channels appears ONCE, which is why this cannot be the channels concatenated.
    pub fn sensme_all(&self) -> Vec<u32> {
        self.songs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.sensme != 0)
            .map(|(i, _)| i as u32)
            .collect()
    }
}

/// Channel names for the HOST PREVIEW's fake library only. The real table — thirteen names, in
/// Sony's channel-id order — is `cinder_db::SENSME_CHANNELS`, and the shell passes that one.
const SAMPLE_CHANNELS: [&str; 4] = ["Active", "Emotional", "Lounge", "Dance"];

/// The time-of-day channels' ids and names, for the SensMe grid's "Now: Evening" line. The names
/// are `cinder_db::SENSME_CHANNELS`'s, which this crate cannot depend on; a test in `cinder-ffi`
/// holds the two tables together.
pub const SENSME_TIME_NAMES: [(u8, &str); 5] = [
    (8, "Morning"),
    (9, "Daytime"),
    (10, "Evening"),
    (11, "Night"),
    (12, "Midnight"),
];
