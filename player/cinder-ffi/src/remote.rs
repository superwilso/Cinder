//! v0.4 library and Now Playing adapter for the shared phone remote.
use crate::net::json_str;
pub use cinder_core::remote::*;

#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const PAGE: &str = include_str!("remote.html");

pub fn start(code: &str) -> Result<u16, String> {
    start_with(code, || PAGE.into(), Api::Full(read))
}

fn now_json(r: &super::Render) -> String {
    let t = r.last_track.as_ref();
    let cover = t
        .and_then(|t| t.album_id)
        .map(|id| cover_of(&r.art_cache_keys, id))
        .unwrap_or_default();
    format!(
        "{{\"title\":{},\"artist\":{},\"album\":{},\"cover\":\"{cover}\",\"playing\":{},\"liked\":{},\"pos\":{},\"dur\":{},\"shuffle\":{},\"repeat\":{}}}",
        json_str(&r.np.title),
        json_str(&r.np.artist),
        json_str(t.map_or("", |t| t.album.as_str())),
        r.np.playing,
        r.np.liked,
        r.play_pos_ms.max(0),
        r.cur_duration_ms.max(0),
        r.np.shuffle,
        r.np.repeat
    )
}

fn read(path: &str, query: &str) -> Option<String> {
    super::read(|r| {
        let lib = r.app.library();
        let keys = &r.art_cache_keys;
        Some(match path {
            "/api/now" => now_json(r),
            "/api/queue" => queue_json(r.app.context(), r.app.context_idx()),
            "/api/search" => search_json(lib, keys, &query_get(query, "q").unwrap_or_default()),
            "/api/albums" => albums_json(
                lib,
                keys,
                query_get(query, "artist").and_then(|a| a.parse().ok()),
            ),
            "/api/artists" => artists_json(lib),
            "/api/playlists" => playlists_json(lib),
            "/api/accounts" => accounts_json(r.app.opt(cinder_ui::opt::Opt::WifiLb)),
            p => {
                let i = p.strip_prefix("/api/album/")?.parse().ok()?;
                album_json(lib, keys, i)?
            }
        })
    })
}
