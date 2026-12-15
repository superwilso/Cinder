//! Small saved state: installed languages, views, play stats, book positions, palettes.
//!
//! Moved out of lib.rs (2026-12-15); behaviour unchanged.

use super::*;

/// The installer's Language checkboxes (`install_cinderhome.sh`): the ticked tags, one per line,
/// e.g. `EN` and `ZH_CN`. No file, or nothing in it that names a language, means English only.
pub(crate) const LANGUAGES_PATH: &str = cinder_ui::i18n::INSTALLED_PATH;

pub(crate) fn installed_languages(path: &str) -> Vec<cinder_ui::i18n::Language> {
    cinder_ui::i18n::installed(path)
}

/// Where the saved views live, beside the liked list and the playlists.
pub(crate) const VIEWS_PATH: &str = "/contents/cinder_views.conf";

/// Read the saved views into the navigator. Called when the library opens.
///
/// Skipped while the UI holds views this side has not written yet: those are newer than the file.
/// Otherwise the file is the truth, so one copied on over USB is picked up on the next open, and a
/// file that could not be read during the boot window is read on the next.
pub(crate) fn load_views(r: &mut Render, path: &str) {
    r.views_path = Some(path.to_string());
    if r.app.views_body() != r.views_saved && !r.views_saved.is_empty() {
        return;
    }
    let body = std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    r.app.set_views_body(&body);
    // What the UI makes of the file, not the file's bytes: a hand-edited file with a stray line
    // must not look like a pending change and be rewritten on the next tap.
    r.views_saved = r.app.views_body();
}

/// Write the saved views if they changed: a temporary file, then a rename. Best-effort, like the
/// settings — a volume that is with the PC keeps the change in memory and the next save retries.
///
/// A file that appeared or changed underneath (the boot window, a PC tool) is merged first: a view
/// on disk that this side does not have by name is kept, so a save can add to the file but never
/// silently drop what it had not read.
pub(crate) fn save_views(r: &mut Render) {
    let Some(path) = r.views_path.clone() else {
        return;
    };
    let body = r.app.views_body();
    if body == r.views_saved {
        return;
    }
    if let Ok(disk) = std::fs::read(&path) {
        let disk = cinder_ui::views::parse(&String::from_utf8_lossy(&disk));
        let saved = cinder_ui::views::parse(&r.views_saved);
        let mut mine = cinder_ui::views::parse(&body);
        // Only views this side never knew about: one it knew and no longer has was deleted here.
        let unseen: Vec<_> = disk
            .into_iter()
            .filter(|d| {
                let known =
                    |vs: &[cinder_ui::views::SavedView]| vs.iter().any(|v| v.id() == d.id());
                !known(&saved) && !known(&mine)
            })
            .collect();
        if !unseen.is_empty() {
            mine.extend(unseen);
            r.app.set_views_body(&cinder_ui::views::serialize(&mine));
        }
    }
    let body = r.app.views_body();
    if write_atomic(&path, &body).is_ok() {
        r.views_saved = body;
    }
}

/// Write the stats file if it has changed and the change has settled for a few seconds, so five
/// taps on the stars are one write. `now` forces it (before the volume is handed to a PC).
pub(crate) fn flush_stats(r: &mut Render, now: bool) {
    if !r.stats.is_dirty() || (!now && r.stats_changed.elapsed().as_secs() < 3) {
        return;
    }
    if let Err(e) = r.stats.flush() {
        // Not every second: push the next attempt out, or a volume that is away for an hour
        // would be an hour of this line.
        r.stats_changed = std::time::Instant::now();
        eprintln!("cinder-ffi: stats not written ({e}) — kept in memory, will retry");
    }
}

/// Write the audiobook places if they changed and have settled for a few seconds. `now` forces it
/// (before the volume is handed to a PC, and at shutdown).
pub(crate) fn flush_books(r: &mut Render, now: bool) {
    if !r.books.is_dirty() || (!now && r.books_changed.elapsed().as_secs() < 3) {
        return;
    }
    if let Err(e) = r.books.flush() {
        r.books_changed = std::time::Instant::now();
        eprintln!("cinder-ffi: audiobook places not written ({e}) — kept in memory, will retry");
    }
}

/// If the track playing is an audiobook chapter, remember how far into it the listener is — and
/// that the book is finished once its last chapter nears its end. Called on the resume file's
/// cadence (`RESUME_POS_EVERY`), and forced on a pause.
pub(crate) fn record_book_pos(r: &mut Render) {
    // No books in the library means the component is off (or nothing is in `LEARNING`): a file
    // there is then just music and has no place to keep.
    if r.app.library().books.is_empty() {
        return;
    }
    let Some(t) = r.last_track.as_ref() else {
        return;
    };
    let Some(dir) = books::book_dir(&t.filename) else {
        return;
    };
    let (dir, file) = (dir.to_string(), t.filename.clone());
    let pos = (r.play_pos_ms.max(0) / 1000) * 1000;
    if let Some((held, want, at)) = r.book_hold.as_ref() {
        if books::holds_back(held, *want, at.elapsed().as_secs(), &file, pos) {
            return;
        }
        r.book_hold = None;
    }
    let (idx, n) = r
        .app
        .library()
        .books
        .iter()
        .find(|b| b.dir == dir)
        .map_or((0, 0), |b| {
            (
                b.paths.iter().position(|p| *p == file).unwrap_or(0),
                b.paths.len(),
            )
        });
    if books::is_finished(idx, n, r.play_pos_ms, r.cur_duration_ms) {
        r.books.finish(&dir, &file);
    } else {
        r.books.record(&dir, &file, pos);
    }
    if r.books.is_dirty() {
        r.books_changed = std::time::Instant::now();
        // The list's label follows, but a redraw is only owed when that list is on screen.
        let r_books = &r.books;
        r_books.apply(&mut r.app.library_mut().books);
        if r.app.current() == cinder_ui::nav::Screen::Books {
            r.dirty = true;
        }
    }
}

/// Read the player's palette folder into the navigator.
///
/// A folder that does not exist means "no palettes". Any OTHER failure — the volume handed to a
/// PC, a FAT error — keeps whatever was loaded before, so a transient read error cannot drop the
/// palette on screen back to Cinder. The outcome is logged only when it changes: this runs every
/// time Settings opens, and the same broken file must not print on every visit.
pub(crate) fn scan_palettes(r: &mut Render) {
    let Some(dir) = r.palette_dir.clone() else {
        return;
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if r.app.set_palettes(Vec::new(), Vec::new()) {
                r.dirty = true;
            }
            return;
        }
        Err(e) => {
            eprintln!(
                "cinder-ffi: palettes: cannot read {}: {e} — keeping the loaded set",
                dir.display()
            );
            return;
        }
    };
    let mut files = Vec::new();
    // When each file arrived, for the picker's "Added" sort: modification time, which is what a
    // copy over USB sets. Keyed by the same lowercased stem `load_files` uses as the id.
    let mut added: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        let Some(stem) = cinder_ui::palette::palette_stem(&name) else {
            continue;
        };
        if let Some(t) = ent
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        {
            added.insert(stem.to_ascii_lowercase(), t.as_secs());
        }
        let body = match ent.metadata() {
            Ok(m) if m.len() > cinder_ui::palette::MAX_BYTES => {
                Err(format!("{} bytes, far larger than a palette", m.len()))
            }
            _ => std::fs::read_to_string(ent.path()).map_err(|e| e.to_string()),
        };
        files.push((name, body));
    }
    let (mut list, skipped) = cinder_ui::palette::load_files(files);
    for p in &mut list {
        p.added = added.get(&p.id).copied().unwrap_or(0);
    }
    let loaded: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
    if r.app.set_palettes(list, skipped.clone()) {
        eprintln!(
            "cinder-ffi: palettes: [{}] from {}",
            loaded.join(", "),
            dir.display()
        );
        for s in &skipped {
            eprintln!("cinder-ffi: palette skipped: {s}");
        }
        r.dirty = true;
    }
}
