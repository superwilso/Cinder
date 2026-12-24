//! Persistent album-art thumbnail cache.
//!
//! WHY THIS EXISTS: the covers on this device are ~1425x1425 JPEGs embedded inside each FLAC, and
//! decoding one costs **365 ms** (measured on device, `cinder-probe --art`). Scaling is cheap
//! afterwards (5 ms). So a library list — eight rows on screen, repainting while a finger drags —
//! can never decode covers on demand; the only workable shape is to decode each album's cover
//! exactly once, ever, and keep the small result.
//!
//! LAYOUT: one raw file per album per size under `/data/cinder/artcache`:
//!   `<key>.t48`  48x48 RGB, 6912 B   — what every list row draws
//!   `<key>.t96`  96x96 RGB, 27648 B  — what the album drill-in draws
//!
//! `<key>` is a hash of the cover's SOURCE FILE PATH, not the album id — see `key_of`.
//! Raw packed RGB, no header: the size IS the validation (a short/corrupt file is rejected by
//! length and simply re-decoded). One file per album rather than a pack file so a partial build is
//! resumable, corruption is isolated to one album, and no rewrite of a large file is ever needed.
//!
//! WHY /db AND NOT /contents: `/contents` is vfat, is handed to the PC during USB-MSC (so it
//! vanishes mid-session), and is the partition that already ate the bad-boot counter once. `/db` is
//! ext4 and USB-MSC never touches it. It was `/data` until 2026-11-19, but `/data` is a 35 MB
//! partition that also holds the launcher's counter and an install's rollback copy: 16 MB of covers
//! for 441 albums left too little for an install. `/db` is 94 MB with ~80 MB free; what it must
//! keep is room for Sony's MTPDB (see `RESERVE`).
//!
//! The whole cache is disposable: delete the directory and it rebuilds. Nothing here is allowed to
//! fail loudly — every I/O error degrades to "no thumbnail", and the UI draws its gradient.

use cinder_ui::art::Image;
use std::os::unix::fs::PermissionsExt;

const DEFAULT_DIR: &str = "/db/cinder/artcache";
/// Where the cache lived until 2026-11-19; moved to `/db` by `ensure_dir`, once.
const OLD_DIR: &str = "/data/cinder/artcache";

/// Cache directory. `CINDER_ART_CACHE` overrides it — used by the tests, and handy on device for
/// pointing a run at a throwaway directory without disturbing the real cache.
pub fn dir() -> String {
    std::env::var("CINDER_ART_CACHE").unwrap_or_else(|_| DEFAULT_DIR.to_string())
}
/// List-row thumbnail edge (must match what `library::thumb` asks for).
pub const T48: usize = 48;
/// Album drill-in cover edge (must match `library::album_view`).
pub const T96: usize = 96;

// "Must match" is now enforced rather than asked for. `library::thumb` falls back to the gradient
// when the cached image is not EXACTLY the requested size, which is silent: the Artists tab asked
// for 44 px against this 48 and drew gradients for every artist, with no error anywhere and the
// decoded covers sitting in memory unused. A mismatch is a build failure now.
const _: () = assert!(T48 == cinder_ui::library::THUMB_PX as usize);
const _: () = assert!(T96 == cinder_ui::library::COVER_PX as usize);

/// The name a cover is filed under on disk.
///
/// NOT the album id. `album_id` is a row number in a database Sony's scanner REBUILDS from
/// scratch, renumbering as it goes, so it names a different album after every rescan while the
/// cached file keeps the old name — and the list then draws last week's cover next to this week's
/// track. Reported 2026-09-09 ("the artwork in the playlist ... are wrong but only the icons"):
/// `365.t48` on the device was dated six days and three rebuilds earlier. Only the ICONS were
/// wrong because the full-size cover on Now Playing is decoded live from the track, and never
/// went near this cache.
///
/// The key is derived from the path of the file the picture is embedded in, which survives a
/// rebuild. Identical covers dedupe for free; a file the user MOVES re-decodes once, which is the
/// correct answer rather than a stale one.
pub fn key_of(source_path: &str) -> u64 {
    // A hash, not the path itself: paths contain '/' and are far longer than a filename wants to
    // be. Collisions cost one wrong thumbnail out of 2^64 and nothing else.
    fnv(source_path.as_bytes())
}

/// FNV-1a.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn path(key: u64, edge: usize) -> String {
    format!("{}/{key:016x}.t{edge}", dir())
}

/// Read one cached thumbnail. None if absent, unreadable, or the wrong length.
pub fn load(key: u64, edge: usize) -> Option<Image> {
    let want = edge * edge * 3;
    let rgb = match std::fs::read(path(key, edge)) {
        Ok(b) => b,
        Err(e) => {
            // Unreadable (wrong owner/mode — see `store`). Drop it so the builder can replace it
            // with one we own; the directory is world-writable precisely so this can work.
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                let _ = std::fs::remove_file(path(key, edge));
            }
            return None;
        }
    };
    if rgb.len() != want {
        // Truncated (a write interrupted by power loss). Drop it; the builder will redo it.
        let _ = std::fs::remove_file(path(key, edge));
        return None;
    }
    Some(Image {
        w: edge,
        h: edge,
        rgb,
    })
}

/// Write one thumbnail. Temp file + rename, so a reader can never see a half-written cover and an
/// interrupted write leaves the old file (or none) rather than a corrupt one.
fn store(key: u64, img: &Image) -> std::io::Result<()> {
    // A FULL /data LOCKS CINDER OUT (#46): the launcher proves it can write its bad-boot counter
    // before it starts the app, and on a full volume it cannot, so every boot goes to stock and the
    // app never runs to clean up. 12,500 songs on one card filled the volume with covers alone. So
    // the cache stops short of a reserve; past it, an album keeps its gradient.
    let need = img.rgb.len() as u64;
    if !room_after(free_bytes(), need) && (prune_orphans() == 0 || !room_after(free_bytes(), need))
    {
        if !RESERVE_SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "cinder-ffi: art cache: /data is down to its last {} MB — no more covers are kept, \
                 the rest draw as gradients",
                RESERVE / 1_048_576
            );
        }
        return Err(std::io::Error::from_raw_os_error(ENOSPC));
    }
    match write_thumb(key, img) {
        // The volume is full. /data is 35 MB on this player and nothing else ever removes a
        // thumbnail, so make room from the covers the library no longer has and try once more.
        Err(e) if e.raw_os_error() == Some(ENOSPC) && prune_orphans() > 0 => write_thumb(key, img),
        r => r,
    }
}

const ENOSPC: i32 = 28;

/// What the cache leaves free on its volume. On `/db` that is Sony's library database: MTPDB.dat
/// (7 MB for 4,914 songs), Cinder's known-good copy of it (the same again), SQLite's journal during
/// a scan and the growth of a bigger library — a full `/db` would break the scan that writes it.
const RESERVE: u64 = 30 * 1_048_576;
static RESERVE_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bytes free to this process on the cache's volume; `u64::MAX` when it cannot be asked, so a
/// failed query never stops the cache (the write itself still reports a real ENOSPC).
fn free_bytes() -> u64 {
    let Ok(c) = std::ffi::CString::new(dir()) else {
        return u64::MAX;
    };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return u64::MAX;
    }
    st.f_bavail as u64 * st.f_frsize as u64
}

/// Has a write been refused for the reserve this run? The builder stops on it.
pub fn full() -> bool {
    RESERVE_SAID.load(std::sync::atomic::Ordering::Relaxed)
}

/// Does writing `need` bytes still leave the reserve?
fn room_after(free: u64, need: u64) -> bool {
    free.saturating_sub(need) >= RESERVE
}

/// The keys the library has a cover for now. Empty until the library has been built once.
static LIVE: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);

/// Tell the cache which covers the library still wants; everything else is an orphan.
pub fn set_live_keys(keys: impl IntoIterator<Item = u64>) {
    if let Ok(mut live) = LIVE.lock() {
        *live = Some(keys.into_iter().collect());
    }
}

/// Delete the thumbnails no album in the library points at, and any half-written file. Returns how
/// many files went.
///
/// WHY: the name is a hash of the cover's file path (`key_of`), so moving the music orphans every
/// thumbnail it had and nothing ever looked for them again. Measured 2026-10-09 after a library
/// moved from internal memory to a new card: 1,015 dead files, 17 MB of the 35 MB volume, and
/// every new cover failing with "No space left on device" — 118 albums drawn as gradients.
///
/// Called only when a write has just failed for want of space, never on a schedule: mid-rescan the
/// library holds a fraction of its albums, and pruning then would throw away covers that are about
/// to be wanted again. With no library built yet (`LIVE` unset or empty) it removes nothing.
pub fn prune_orphans() -> usize {
    let live = match LIVE.lock() {
        Ok(g) => g.clone().unwrap_or_default(),
        Err(_) => return 0,
    };
    if live.is_empty() {
        return 0;
    }
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let orphan = match name.rsplit_once('.') {
                Some((_, "part")) => true,
                Some((stem, ext)) if ext == format!("t{T48}") || ext == format!("t{T96}") => {
                    u64::from_str_radix(stem, 16).map_or(true, |k| !live.contains(&k))
                }
                _ => false, // `version`, and anything that is not ours
            };
            if orphan && std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    if n > 0 {
        eprintln!(
            "cinder-ffi: art cache: out of space — removed {n} thumbnails no album uses any more"
        );
    }
    n
}

fn write_thumb(key: u64, img: &Image) -> std::io::Result<()> {
    let final_path = path(key, img.w);
    let tmp = format!("{final_path}.part");
    if let Err(e) = std::fs::write(&tmp, &img.rgb) {
        // A full volume leaves a short `.part` behind, which is space the retry needs.
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // World-readable ON PURPOSE. cinder-home runs as uid 100, but cinder-probe (and anything else
    // run over adb) runs as root, so whichever builds the cache first decides who can use it —
    // and root's default 0600 locks the app out of its own covers. Same reason ensure_dir opens
    // the directory up: a root-created 0755 directory is one the app cannot write into.
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o666))?;
    std::fs::rename(&tmp, &final_path)
}

/// True if this album's thumbnails are already cached at both sizes AND we can actually read them.
///
/// Readability is part of the question, not a detail: `metadata` succeeds on a file this process
/// has no permission to open, so a length-only check would mark a cover "cached" that we can never
/// draw — and the builder would skip it forever. That is a live scenario here, because the cache
/// may be built by cinder-probe as root or by cinder-home as uid 100.
fn usable(key: u64, edge: usize) -> bool {
    match std::fs::File::open(path(key, edge)) {
        Ok(f) => f
            .metadata()
            .map(|m| m.len() as usize == edge * edge * 3)
            .unwrap_or(false),
        Err(_) => false,
    }
}

pub fn is_cached(key: u64) -> bool {
    usable(key, T48) && usable(key, T96)
}

/// Does this album have its list-row thumbnail? The builder decodes these albums first.
pub fn has_thumb(key: u64) -> bool {
    usable(key, T48)
}

/// The album drill-in and grid cover: the 96, or the 48 enlarged when only that one fitted (#46).
pub fn load_cover(key: u64) -> Option<Image> {
    load(key, T96).or_else(|| load(key, T48).map(|t| t.scaled_to(T96, T96)))
}

/// What one 48 takes on /data: 6912 bytes, rounded up to ext4's 4 KB blocks.
const T48_ON_DISK: u64 = 8192;

/// Is there room for a 96 that still leaves every album missing its 48 room for one?
///
/// WHY: a 96 is four times a 48, and /data holds about 700 albums at both sizes. Taking them in
/// library order, the first 700 albums got both and the rest got nothing (#46, ~1,200 albums). The
/// rows are what every list draws, so they come first: a 96 is only kept when it leaves the reserve
/// AND a 48 for each of `missing_48` other albums, and the rest of the space goes to 96s afterwards.
pub fn cover_fits(missing_48: usize) -> bool {
    static PRUNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let fits = || t96_fits(free_bytes(), missing_48);
    // Orphans from a moved library hold space the 96s could have (see `prune_orphans`); clearing
    // them once per run is enough, they do not come back while it runs.
    fits()
        || (!PRUNED.swap(true, std::sync::atomic::Ordering::Relaxed)
            && prune_orphans() > 0
            && fits())
}

fn t96_fits(free: u64, missing_48: usize) -> bool {
    room_after(
        free,
        (T96 * T96 * 3) as u64 + missing_48 as u64 * T48_ON_DISK,
    )
}

/// Load every already-cached 48x48 thumbnail for the given albums. Called once at library build,
/// before the builder thread starts, so a device that has run before shows covers immediately.
/// TWO key spaces, on purpose: the map handed to the UI is keyed by `album_id`, because that is
/// what a row on screen knows about itself in THIS database, while the file it was read from is
/// named by the stable key. The volatile id never reaches the disk and the stable key never has
/// to be threaded through the renderer.
pub fn load_all(
    sources: impl Iterator<Item = (i64, u64)>,
) -> std::collections::HashMap<i64, Image> {
    let mut out = std::collections::HashMap::new();
    for (album_id, key) in sources {
        if let Some(img) = load(key, T48) {
            out.insert(album_id, img);
        }
    }
    out
}

/// Decode one album's cover and write both sizes. Returns the 48x48 for the live UI map.
///
/// `object_id` is any track on the album — they all embed the same picture.
/// The 96 is written only when `cover_fits(missing_48)`: `missing_48` counts the OTHER albums
/// still without a 48, which come before it.
pub fn build_one(db: &cinder_db::Db, key: u64, object_id: i64, missing_48: usize) -> Option<Image> {
    let native = crate::art_load::load(db, object_id)?;
    let t96 = native.scaled_to(T96, T96);
    // 48 comes from the 96, not from the native decode: with an area-averaging scaler the two-step
    // reduction is equivalent to the one-step one, and it reads 96x96 instead of ~1425x1425.
    let t48 = t96.scaled_to(T48, T48);
    // The native decode is the big allocation (a 1425x1425 cover is 6 MB of RGB). Drop it before
    // touching the filesystem so the peak doesn't overlap with anything else this thread does —
    // this process has already died once from allocation failure under fragmentation.
    drop(native);
    // The 48 first: it is the one every list row draws (see `cover_fits`).
    if !usable(key, T48) {
        if let Err(e) = store(key, &t48) {
            eprintln!("cinder-ffi: art cache: write {key:016x}.t48 failed: {e}");
            return None;
        }
    }
    if cover_fits(missing_48) {
        if let Err(e) = store(key, &t96) {
            eprintln!("cinder-ffi: art cache: write {key:016x}.t96 failed: {e}");
        }
    }
    Some(t48)
}

/// `build_one` for an album, from `object_id` (the track the database names as its cover source)
/// and, failing that, from the album's other tracks in turn. `build_one`'s "they all embed the same
/// picture" is usually true and not always: a track re-tagged after the scan (its recorded art
/// offset is stale), a picture that will not decode, one track with art among tracks without. That
/// album drew a gradient on its page and in the grid while the song playing showed its cover on
/// Now Playing (#53, 2026-11-05). Not while the music is unmounted — if the first track's file is
/// not there, none of the others are, and the builder's later rounds try again.
pub fn build_for_album(
    db: &cinder_db::Db,
    key: u64,
    album_id: i64,
    object_id: i64,
    missing_48: usize,
) -> Option<Image> {
    if let Some(t48) = build_one(db, key, object_id, missing_48) {
        return Some(t48);
    }
    let first = db.track_by_object_id(object_id).ok().flatten()?;
    std::fs::metadata(&first.filename).ok()?;
    db.album_tracks(album_id)
        .ok()?
        .iter()
        .filter(|t| t.object_id != object_id)
        .take(24)
        .find_map(|t| build_one(db, key, t.object_id, missing_48))
}

/// Cache a decoded PICTURE at both sizes and hand back the 48. The same two writes `build_one`
/// makes, for a cover that came from an image file rather than out of a track — a playlist's own
/// artwork (`playlist_cover_images`).
///
/// Split from `build_one` rather than parameterised: that one's whole job is resolving an
/// `object_id` through the media database, and there is no object id here.
pub fn store_image(key: u64, native: &Image) -> Option<Image> {
    let t96 = native.scaled_to(T96, T96);
    // 48 from the 96, for the reason `build_one` gives: with an area-averaging scaler the two-step
    // reduction is equivalent and reads 96x96 instead of the native decode.
    let t48 = t96.scaled_to(T48, T48);
    if let Err(e) = store(key, &t96) {
        eprintln!("cinder-ffi: art cache: write {key:016x}.t96 failed: {e}");
    }
    if let Err(e) = store(key, &t48) {
        eprintln!("cinder-ffi: art cache: write {key:016x}.t48 failed: {e}");
    }
    // The thumbnail is returned even when the WRITE failed: it is already decoded and correct, and
    // a read-only cache directory should cost a re-decode next boot, not a missing cover now.
    Some(t48)
}

/// Create the cache directory. Returns false if it isn't usable (then the whole feature no-ops).
pub fn ensure_dir() -> bool {
    let d = dir();
    if let Err(e) = std::fs::create_dir_all(&d) {
        eprintln!("cinder-ffi: art cache: {d} unusable ({e}) — covers stay as gradients");
        return false;
    }
    if std::env::var_os("CINDER_ART_CACHE").is_none() {
        migrate(OLD_DIR, &d);
    }
    // See `store`: the builder may run as root (probe) or uid 100 (the app), and both must be able
    // to add files. Best-effort — it fails harmlessly when we don't own the directory.
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o777));
    discard_if_stale(&d);
    true
}

/// Move the covers from where the cache used to live, once: copy each file that is not already in
/// `to`, then delete it from `from`, then the empty directory. A copy that fails (no room) stops the
/// move and leaves the rest where it was; the builder makes what is missing either way.
fn migrate(from: &str, to: &str) {
    let Ok(rd) = std::fs::read_dir(from) else {
        return;
    };
    let (mut moved, mut failed) = (0usize, false);
    for e in rd.flatten() {
        let dst = std::path::Path::new(to).join(e.file_name());
        if !dst.exists() && std::fs::copy(e.path(), &dst).is_err() {
            failed = true;
            break;
        }
        let _ = std::fs::remove_file(e.path());
        moved += 1;
    }
    if !failed {
        let _ = std::fs::remove_dir(from);
    }
    eprintln!(
        "cinder-ffi: art cache: moved {moved} file(s) from {from} to {to}{}",
        if failed { " (stopped: no room)" } else { "" }
    );
}

/// Cache format/quality version. **Bump this whenever the thumbnails a given cover produces
/// change** — a new scaler, a new size, a new colour treatment.
///
/// Without it a quality fix is invisible on any device that already has a cache: the stored files
/// are still the right LENGTH, so `load` accepts them and `is_cached` reports done, and the
/// improved code never runs against a real library. Version 2 is the switch from bilinear to
/// area-averaged downscaling (see `Image::scaled_to`).
/// Version 3 is the switch from album-id filenames to content-stable ones (see `key_of`). The
/// bump is what sweeps the old id-named files: nothing will ever look them up again, so without
/// it they would sit in the cache directory for ever.
const CACHE_VERSION: &str = "3";

/// Drop the cached thumbnails when they were produced by a different version of the scaler. Runs
/// once per process at `ensure_dir`; a rebuild is background work the app already knows how to do,
/// and the whole cache is disposable by design.
fn discard_if_stale(d: &str) {
    let stamp = format!("{d}/version");
    if std::fs::read_to_string(&stamp)
        .map(|v| v.trim() == CACHE_VERSION)
        .unwrap_or(false)
    {
        return;
    }
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            let stale = p
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x == format!("t{T48}") || x == format!("t{T96}"))
                .unwrap_or(false);
            if stale && std::fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
    }
    if n > 0 {
        eprintln!(
            "cinder-ffi: art cache: discarded {n} thumbnails from an older scaler — \
                   they rebuild in the background"
        );
    }
    let _ = std::fs::write(&stamp, CACHE_VERSION);
    let _ = std::fs::set_permissions(&stamp, std::fs::Permissions::from_mode(0o666));
}

/// What the cover cache will show and build, worked out from the database and the cache files
/// alone — no render state, so a library reload does it BEFORE taking the lock (the thumbnail
/// reads were ~0.3 s of a background reload's frozen swap-in; #57).
pub struct ArtPlan {
    pub sources: Vec<(i64, i64, u64)>,
    pub cached: std::collections::HashMap<i64, cinder_ui::art::Image>,
    pub todo: Vec<(i64, i64, u64)>,
    pub missing_48: usize,
}

pub fn plan(db: &cinder_db::Db) -> Option<ArtPlan> {
    if !ensure_dir() {
        return None;
    }
    let sources = match db.album_cover_sources() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("cinder-ffi: art cache: album source query failed: {e}");
            return None;
        }
    };
    // Anything already on disk shows up on this first frame. The cache is addressed by the cover's
    // SOURCE PATH, not by album_id — Sony renumbers album ids on every rescan, and a cache keyed on
    // them serves the previous database's covers (see `key_of`).
    let mut sources: Vec<(i64, i64, u64)> = sources
        .into_iter()
        .map(|(aid, oid, src)| (aid, oid, key_of(&src)))
        .collect();
    // AND THE ALBUMS SONY FOUND NO COVER FOR, whose art is an image file in their folder
    // (`art_load::folder_cover`). Keyed by the FOLDER, which the database already knows — so the
    // key needs no disk access at boot, when the music is not mounted yet — with a suffix no audio
    // path can end in, so it can never collide with an embedded cover's key.
    {
        let bare = db.albums_without_cover().unwrap_or_default();
        if !bare.is_empty() {
            let ids: Vec<i64> = bare.iter().map(|(_, oid)| *oid).collect();
            let paths = db.tracks_by_object_ids(&ids).unwrap_or_default();
            for (aid, oid) in bare {
                let dir = paths.get(&oid).and_then(|t| {
                    std::path::Path::new(&t.filename)
                        .parent()
                        .map(|d| d.to_string_lossy().into_owned())
                });
                if let Some(dir) = dir {
                    sources.push((aid, oid, key_of(&format!("{dir}/#folder-cover"))));
                }
            }
        }
    }
    let cached = load_all(sources.iter().map(|(aid, _, k)| (*aid, *k)));
    let mut todo: Vec<(i64, i64, u64)> = sources
        .iter()
        .copied()
        .filter(|(_, _, k)| !is_cached(*k))
        .collect();
    // Albums with no row thumbnail first; the ones that only lack a 96 wait for space (#46).
    todo.sort_by_cached_key(|(_, _, k)| has_thumb(*k));
    let missing_48 = todo.iter().filter(|(_, _, k)| !has_thumb(*k)).count();
    Some(ArtPlan {
        sources,
        cached,
        todo,
        missing_48,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CINDER_ART_CACHE` is process-global, so these tests cannot run concurrently with each
    /// other — without this they interleave and one test reads another's directory.
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn tmp(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("cinder_art_test_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }

    fn img(edge: usize, fill: u8) -> Image {
        Image {
            w: edge,
            h: edge,
            rgb: vec![fill; edge * edge * 3],
        }
    }

    /// #53: the album's named cover source will not decode (here: not an image at all); the next
    /// track's embedded picture is used instead, and lands in the cache under the album's key.
    #[test]
    fn covers_move_once_from_the_old_folder() {
        let base = std::env::temp_dir().join(format!("cinder_art_move_{}", std::process::id()));
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a.t48"), b"a").unwrap();
        std::fs::write(old.join("b.t96"), b"old b").unwrap();
        std::fs::write(new.join("b.t96"), b"new b").unwrap();
        migrate(old.to_str().unwrap(), new.to_str().unwrap());
        assert!(!old.exists(), "the old folder is gone");
        assert_eq!(std::fs::read(new.join("a.t48")).unwrap(), b"a");
        assert_eq!(
            std::fs::read(new.join("b.t96")).unwrap(),
            b"new b",
            "a file already moved is kept"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_album_takes_its_cover_from_another_track_when_the_first_fails() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("album_fallback");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        let bad = format!("{d}/one.mp3");
        let good = format!("{d}/two.flac");
        std::fs::write(&bad, b"ID3 not a picture at all, the offset is stale").unwrap();
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 4, 4);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&[0x30u8; 4 * 4 * 3])
                .unwrap();
        }
        let mut file = b"fLaC....".to_vec();
        let off = file.len();
        file.extend_from_slice(&png);
        std::fs::write(&good, &file).unwrap();
        let sql = format!(
            "CREATE TABLE albums (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
             CREATE TABLE artists (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT, imagefile TEXT, face_x INTEGER, face_y INTEGER, face_w INTEGER, face_h INTEGER);
             CREATE TABLE schema (prop_type INTEGER, akey INTEGER, data_type INTEGER, prop_name TEXT, PRIMARY KEY(prop_type,akey));
             CREATE TABLE object_ext_int (object_id INTEGER, akey INTEGER, value INTEGER DEFAULT 0, PRIMARY KEY(object_id,akey));
             CREATE TABLE images (id INTEGER PRIMARY KEY, dataform INTEGER, dataoffset INTEGER, datasize INTEGER, value TEXT, digest TEXT, bmpfile TEXT, bmpwidth INTEGER, bmpheight INTEGER);
             CREATE TABLE releaseyears (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
             CREATE TABLE object_body (object_id INTEGER PRIMARY KEY AUTOINCREMENT, object_type INTEGER NOT NULL, parent_id INTEGER, reference_id INTEGER,
                 child_index INTEGER, media_type INTEGER DEFAULT 0, format INTEGER DEFAULT 0, initial INTEGER, sort_str TEXT, search_str TEXT, title TEXT DEFAULT '',
                 addedtime INTEGER DEFAULT 0, filename TEXT, filesize INTEGER, series_no INTEGER, disc_no INTEGER, is_high_resolution INTEGER,
                 album_id INTEGER, artist_id INTEGER, albumartist_id INTEGER, releaseyear_id INTEGER, othumb_id INTEGER, mthumb_id INTEGER);
             INSERT INTO albums VALUES (10,0,'keine macht','keine macht','Keine Macht für Niemand');
             INSERT INTO images (id,dataform,dataoffset,datasize,value) VALUES (1,0,4,20,'{bad}');
             INSERT INTO images (id,dataform,dataoffset,datasize,value) VALUES (2,0,{off},{len},'{good}');
             INSERT INTO object_body (object_id,object_type,media_type,title,filename,series_no,disc_no,album_id,othumb_id) VALUES (1,1,1,'Wir müssen hier raus!','{bad}',1,1,10,1);
             INSERT INTO object_body (object_id,object_type,media_type,title,filename,series_no,disc_no,album_id,othumb_id) VALUES (2,1,1,'Feierabend','{good}',2,1,10,2);",
            len = png.len()
        );
        let db = cinder_db::Db::open_in_memory_with(|c| c.execute_batch(&sql)).unwrap();
        assert!(
            build_one(&db, 77, 1, 0).is_none(),
            "the named source alone: nothing"
        );
        let t48 = build_for_album(&db, 77, 10, 1, 0).expect("the second track's cover");
        assert_eq!((t48.w, t48.h), (T48, T48));
        assert!(is_cached(77), "both sizes kept under the album's key");
        std::fs::remove_file(&good).unwrap();
        std::fs::remove_file(&bad).unwrap();
        assert!(
            build_for_album(&db, 78, 10, 1, 0).is_none(),
            "music not there: no hunting"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    /// #46: the cache filled /data and the launcher could no longer write its counter.
    #[test]
    fn a_cover_that_would_eat_the_reserve_is_not_kept() {
        let t96 = (T96 * T96 * 3) as u64;
        assert!(
            room_after(RESERVE + t96, t96),
            "exactly the reserve left after it"
        );
        assert!(!room_after(RESERVE + t96 - 1, t96));
        assert!(!room_after(0, t96), "a full volume");
        assert!(room_after(u64::MAX, t96), "a volume that cannot be asked");
    }

    /// #46: with ~1,200 albums the 96s took the space the later albums' 48s needed.
    #[test]
    fn a_cover_leaves_room_for_the_rows_still_missing() {
        let t96 = (T96 * T96 * 3) as u64;
        assert!(t96_fits(RESERVE + t96, 0));
        assert!(
            !t96_fits(RESERVE + t96, 1),
            "one album still without a row thumbnail"
        );
        assert!(t96_fits(RESERVE + t96 + 500 * T48_ON_DISK, 500));
        assert!(!t96_fits(RESERVE + t96 + 500 * T48_ON_DISK - 1, 500));
    }

    #[test]
    fn a_missing_cover_is_the_row_thumbnail_enlarged() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("enlarge");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        store(5, &img(T48, 0x44)).unwrap();
        assert!(has_thumb(5) && !is_cached(5));
        let c = load_cover(5).expect("the 48 stands in");
        assert_eq!((c.w, c.h), (T96, T96));
        assert!(c.rgb.iter().all(|&b| b == 0x44));
        store(5, &img(T96, 0x99)).unwrap();
        assert_eq!(load_cover(5).unwrap().rgb[0], 0x99, "the real 96 wins");
        assert!(load_cover(6).is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    /// The 2026-10-09 failure: a library that moved leaves every old thumbnail behind.
    #[test]
    fn orphans_go_and_live_covers_the_version_stamp_and_an_unbuilt_library_are_safe() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("prune");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        for key in [1u64, 2] {
            store(key, &img(T48, 1)).unwrap();
            store(key, &img(T96, 1)).unwrap();
        }
        std::fs::write(format!("{d}/0000000000000003.t48.part"), b"half").unwrap();
        *LIVE.lock().unwrap() = None;
        assert_eq!(
            prune_orphans(),
            0,
            "no library built yet: nothing is an orphan"
        );
        set_live_keys([]);
        assert_eq!(
            prune_orphans(),
            0,
            "an empty library is a failed open, not a reason to wipe"
        );
        set_live_keys([1]);
        assert_eq!(prune_orphans(), 3);
        assert!(is_cached(1) && !is_cached(2));
        assert!(std::path::Path::new(&format!("{d}/version")).exists());
        *LIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn round_trips_and_reports_cached() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("roundtrip");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        assert!(!is_cached(7));
        store(7, &img(T48, 0xAB)).unwrap();
        store(7, &img(T96, 0xCD)).unwrap();
        assert!(is_cached(7));
        let back = load(7, T48).expect("cached 48 reads back");
        assert_eq!((back.w, back.h), (T48, T48));
        assert!(back.rgb.iter().all(|&b| b == 0xAB));
        assert_eq!(load(7, T96).unwrap().rgb[0], 0xCD);
        std::fs::remove_dir_all(&d).ok();
    }

    /// A write cut short by power loss must not be served as a cover — and must not be sticky
    /// either, or that album would never get another chance.
    #[test]
    fn truncated_file_is_rejected_and_removed() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("truncated");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        let p9 = path(9, T48);
        std::fs::write(&p9, vec![0u8; 100]).unwrap();
        assert!(load(9, T48).is_none());
        assert!(
            !std::path::Path::new(&p9).exists(),
            "corrupt file left behind"
        );
        assert!(!is_cached(9));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn load_all_skips_missing() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("loadall");
        std::env::set_var("CINDER_ART_CACHE", &d);
        assert!(ensure_dir());
        store(1, &img(T48, 1)).unwrap();
        store(3, &img(T48, 3)).unwrap();
        // album_id -> key is deliberately NOT the identity here: the map the UI gets is keyed by
        // album id, the files are keyed by cover source, and the test should not accidentally
        // pass by conflating the two.
        let m = load_all([(100i64, 1u64), (200, 2), (300, 3)].into_iter());
        assert_eq!(m.len(), 2);
        assert!(m.contains_key(&100) && m.contains_key(&300) && !m.contains_key(&200));
        std::fs::remove_dir_all(&d).ok();
    }

    /// The cache must survive Sony renumbering the albums.
    ///
    /// This is the 2026-09-09 bug in miniature: the scanner rebuilds the store and hands the same
    /// album a different `album_id`, so a cache filed under the id serves the PREVIOUS database's
    /// cover. Keying on the file the picture came out of makes a renumber a no-op, and — the half
    /// that actually bit — makes two DIFFERENT albums that briefly share an id impossible to
    /// confuse.
    #[test]
    fn the_cache_key_follows_the_cover_not_the_album_id() {
        let a = "/data/mnt/internal/MUSIC/Bay Ledges - Rivers/06 - Bay Ledges - Fool.flac";
        let b = "/data/mnt/internal/MUSIC/Virgo Rising - Tristan/01 - Virgo Rising - Tristan.flac";

        // Same cover source => same file, whatever the database calls the album this week.
        assert_eq!(
            key_of(a),
            key_of(a),
            "the key must be a pure function of the path"
        );
        // Different covers => different files, even when a rebuild gives them a neighbour's id.
        assert_ne!(key_of(a), key_of(b));
        assert_ne!(path(key_of(a), T48), path(key_of(b), T48));

        // And the name carries no album id at all, so nothing can reintroduce the coupling.
        let name = path(key_of(a), T48);
        assert!(name.ends_with(".t48"));
        let stem = name.rsplit('/').next().unwrap().trim_end_matches(".t48");
        assert_eq!(stem.len(), 16, "16 hex digits: {stem}");
        assert!(stem.chars().all(|c| c.is_ascii_hexdigit()));
    }

    /// A cache written by an older scaler must be discarded, not silently reused — otherwise a
    /// quality fix never reaches a device that already has thumbnails.
    #[test]
    fn stale_cache_is_discarded_and_restamped() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("stale");
        std::env::set_var("CINDER_ART_CACHE", &d);
        // Pretend an old build left thumbnails behind with no version stamp.
        std::fs::create_dir_all(&d).unwrap();
        let _ = std::fs::remove_file(format!("{d}/version"));
        store(11, &img(T48, 0x10)).unwrap();
        store(11, &img(T96, 0x10)).unwrap();
        assert!(
            is_cached(11),
            "precondition: the old thumbnails are present"
        );

        assert!(ensure_dir());
        assert!(!is_cached(11), "an older scaler's thumbnails were kept");
        assert_eq!(
            std::fs::read_to_string(format!("{d}/version"))
                .unwrap()
                .trim(),
            CACHE_VERSION
        );

        // Second run: same version, so a freshly built cache survives.
        store(11, &img(T48, 0x20)).unwrap();
        store(11, &img(T96, 0x20)).unwrap();
        assert!(ensure_dir());
        assert!(is_cached(11), "a current-version cache was wiped");
    }
}
