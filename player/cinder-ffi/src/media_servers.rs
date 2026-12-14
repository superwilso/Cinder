//! Settings ▸ Wi-Fi ▸ Media servers (`cinder_core::media`).
//!
//! The search and each folder run on a thread (the network can take seconds); the frame loop's
//! `media_tick` hands the result to the page. One at a time: the page ignores taps while it waits.

use super::*;

pub(crate) enum MediaJob {
    Search,
    /// Browse folder `id` of the server, to be the page's level `depth`, titled `title`.
    Browse {
        server: media::Server,
        id: String,
        depth: usize,
        title: String,
    },
    /// Search the server for `query`, the results to be level `depth`.
    Find {
        server: media::Server,
        query: String,
        depth: usize,
    },
}

enum MediaDone {
    Servers(Result<Vec<media::Server>, String>),
    Folder {
        depth: usize,
        title: String,
        got: Result<Vec<media::Entry>, String>,
        /// A folder (the page offers a search in it), not a search's results.
        searchable: bool,
    },
}

static MEDIA_DONE: Mutex<Option<MediaDone>> = Mutex::new(None);

pub(crate) fn media_job(job: MediaJob) {
    let spawned = std::thread::Builder::new()
        .name("cinder-media".into())
        .stack_size(192 * 1024)
        .spawn(move || {
            let done = match job {
                MediaJob::Search => {
                    MediaDone::Servers(media::discover(std::time::Duration::from_millis(3000)))
                }
                MediaJob::Browse {
                    server,
                    id,
                    depth,
                    title,
                } => MediaDone::Folder {
                    depth,
                    title,
                    got: media::browse(&server, &id),
                    searchable: true,
                },
                MediaJob::Find {
                    server,
                    query,
                    depth,
                } => MediaDone::Folder {
                    depth,
                    got: media::search(&server, &query),
                    title: query,
                    searchable: false,
                },
            };
            *MEDIA_DONE.lock().unwrap() = Some(done);
        });
    if spawned.is_err() {
        *MEDIA_DONE.lock().unwrap() =
            Some(MediaDone::Servers(Err("could not start the search".into())));
    }
}

/// A server's or folder's entries as the page's rows.
fn media_rows(v: &[media::Entry]) -> Vec<cinder_ui::media_server::Entry> {
    v.iter()
        .map(|e| match e {
            media::Entry::Folder { title, count, .. } => cinder_ui::media_server::Entry {
                title: title.clone(),
                sub: count
                    .map(|n| cinder_ui::ui_format!("{n} items", n = n))
                    .unwrap_or_default(),
                folder: true,
                unplayable: false,
            },
            media::Entry::Song(s) => cinder_ui::media_server::Entry {
                title: s.title.clone(),
                sub: [s.artist.as_str(), s.album.as_str()]
                    .iter()
                    .filter(|x| !x.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · "),
                folder: false,
                unplayable: s.url.is_empty(),
            },
        })
        .collect()
}

/// Row `index` of the page's level `depth` was tapped: open the server or folder, or play the song
/// and the rest of its folder.
pub(crate) fn media_open(r: &mut Render, depth: usize, index: usize) {
    if depth == 0 {
        let Some(sv) = r.media_servers.get(index).cloned() else {
            return;
        };
        r.media_levels.clear();
        r.media_server = Some(sv.clone());
        media_job(MediaJob::Browse {
            id: "0".into(),
            depth: 1,
            title: sv.name.clone(),
            server: sv,
        });
        return;
    }
    r.media_levels.truncate(depth);
    let (Some(sv), Some(level)) = (r.media_server.clone(), r.media_levels.get(depth - 1)) else {
        return;
    };
    match level.get(index) {
        Some(media::Entry::Folder { id, title, .. }) => media_job(MediaJob::Browse {
            server: sv,
            id: id.clone(),
            depth: depth + 1,
            title: title.clone(),
        }),
        Some(media::Entry::Song(_)) => {
            let songs: Vec<media::Song> = level
                .iter()
                .filter_map(|e| match e {
                    media::Entry::Song(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            let start = level[..index]
                .iter()
                .filter(|e| matches!(e, media::Entry::Song(_)))
                .count();
            if media::play(songs, start) {
                media_show_now(r);
            } else {
                r.app.notify("Not a format the player plays");
            }
        }
        None => {}
    }
    r.dirty = true;
}

static MEDIA_ART: Mutex<Option<(String, cinder_ui::art::Image)>> = Mutex::new(None);

/// Now Playing while a server's song plays: its title, artist, progress and cover. When the songs
/// end, the library's song goes back.
pub(crate) fn media_np(r: &mut Render) {
    let Some((song, i, _)) = media::now() else {
        if r.media_np.take().is_some() {
            show_library_np(r);
        }
        return;
    };
    if r.media_np.as_ref().map(|m| m.0) != Some(i) {
        r.media_np = Some((i, song.art.clone()));
        r.np.title = song.title.clone();
        r.np.artist = song.artist.clone();
        r.np.liked = false;
        r.art_full = None;
        r.art_thumb = None;
        bake_gradient_art(r);
        // Not a library song: no library cover may claim the slot.
        r.art_key = Some(-1);
        if !song.art.is_empty() {
            let url = song.art.clone();
            let _ = std::thread::Builder::new()
                .name("cinder-media-art".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    if let Ok((200, b)) = cast::http_bytes("GET", &url, &[], "") {
                        if let Some(img) = art_load::decode(&b) {
                            *MEDIA_ART.lock().unwrap() = Some((url, img));
                        }
                    }
                });
        }
    }
    if let Some((url, img)) = MEDIA_ART.lock().unwrap().take() {
        if r.media_np.as_ref().is_some_and(|m| m.1 == url) {
            r.art_full = Some(img.scaled_to(480, 480));
            r.art_thumb = Some(img.scaled_to(92, 92));
        }
    }
    let (pos, paused) = media::position().unwrap_or((0, false));
    r.np.playing = !paused;
    if r.scrub_ms.is_none() {
        set_progress(&mut r.np, pos, song.dur_ms);
    }
    r.dirty = true;
}

/// The page's strip: the song playing from a server and its place in the folder.
pub(crate) fn media_show_now(r: &mut Render) {
    let line = media::now()
        .map(|(s, i, n)| format!("{} ({i}/{n})", s.title))
        .unwrap_or_default();
    r.app.media_set_playing(&line);
    media_np(r);
    r.dirty = true;
}

pub(crate) fn media_tick(r: &mut Render) {
    if media::active() || r.media_np.is_some() {
        media_np(r);
    }
    let Some(done) = MEDIA_DONE.lock().unwrap().take() else {
        return;
    };
    match done {
        MediaDone::Servers(Ok(v)) => {
            let rows = v
                .iter()
                .map(|s| cinder_ui::media_server::Entry {
                    title: s.name.clone(),
                    folder: true,
                    ..Default::default()
                })
                .collect();
            r.media_servers = v;
            r.app.media_set_servers(rows);
        }
        MediaDone::Folder {
            depth,
            title,
            got: Ok(v),
            searchable,
        } => {
            r.media_levels.truncate(depth - 1);
            r.app.media_push(depth, &title, media_rows(&v), searchable);
            r.media_levels.push(v);
        }
        MediaDone::Servers(Err(e)) | MediaDone::Folder { got: Err(e), .. } => {
            eprintln!("cinder-ffi: media servers: {e}");
            r.app.media_fail(&e);
        }
    }
    r.dirty = true;
}
