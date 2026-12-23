//! The worker reads immutable snapshots. The render thread owns play and queue
//! edits. Check a request at both boundaries in case a rescan or source change
//! happened while it waited for the next frame.
use crate::backend::{LoadState, Snapshot};
use crate::queue::Queue;
use crate::Ui;
use cinder_core::net::json_str;
use cinder_core::remote::{self, query_get, Cmd, LibraryAction};
use std::sync::Arc;

pub(super) const API: remote::LibraryApi = remote::LibraryApi { read, prepare, say };

fn say(why: &str) -> String {
    say_in(crate::prefs::language(), why)
}

pub(super) fn say_in(language: cinder_ui::i18n::Language, why: &str) -> String {
    // HTTP workers run outside the renderer's thread-local language context.
    let _guard = cinder_ui::i18n::enter(language);
    cinder_ui::i18n::text(why).to_string()
}

fn revision(s: &Snapshot) -> String {
    // A saved browser tab can outlive a process restart, which resets both counters.
    static START: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    let epoch = START.get_or_init(|| {
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos()
    });
    format!("{epoch}-{}-{}", remote::generation(), s.library_rev)
}

fn target(s: &Snapshot, q: &Queue) -> String {
    // The queue can advance without a new library. Include the service's
    // actual song as well as the selection during a pending skip.
    format!("{}-{}-{:?}-{:?}", q.rev, q.idx, q.now(), s.now_id)
}

fn source() -> crate::live::Source {
    crate::ui()
        .lock()
        .unwrap()
        .as_ref()
        .map_or((0, false), Ui::live)
}

fn local(s: &Snapshot, kind: u8) -> bool {
    s.lib == LoadState::Ready
        && kind == 0
        && !crate::servers::on()
        && !crate::receiver::on()
        && !crate::speakers::on()
        && !crate::fm::on()
}

fn now(s: &Arc<Snapshot>, live: crate::live::Source) -> String {
    let shown = crate::live::view(s, live);
    let active = local(s, live.0);
    let id = shown.now_id;
    let cover = id
        .and_then(|id| shown.song(id))
        .map(|row| remote::cover_of(&s.album_art, row.album_id))
        .unwrap_or_default();
    let (stamp, current) = {
        let q = crate::queue();
        (target(s, &q), q.now())
    };
    let can_like = active && id == current && id.is_some_and(|id| s.song(id).is_some());
    format!(
        r#"{{"title":{},"artist":{},"playing":{},"pos":{},"dur":{},"cover":"{}","liked":{},"canLike":{},"local":{},"rev":"{}","target":"{}"}}"#,
        json_str(&shown.title),
        json_str(&shown.artist),
        shown.playing,
        shown.pos_ms.max(0),
        shown.total_ms.max(0),
        cover,
        id.is_some_and(|id| s.liked.contains(&id)),
        can_like,
        active,
        revision(s),
        stamp
    )
}

fn read(path: &str, query: &str) -> Option<String> {
    // Needs no library, and no say in what is playing.
    if path == "/api/accounts" {
        return Some(remote::accounts_json(crate::wifi::cinder_wifi_lb() != 0));
    }
    let s = crate::backend().snapshot();
    if path == "/api/now" {
        let _guard = cinder_ui::i18n::enter(crate::prefs::language());
        return Some(now(&s, source()));
    }
    if path == "/api/queue" {
        // Keep the lock out of title formatting and JSON escaping. Missing
        // songs retain their original indices so taps never shift by one.
        let (at, from, ids, stamp) = {
            let q = crate::queue();
            let from = q.idx.saturating_sub(3).min(q.list.len());
            let to = q.idx.saturating_add(200).min(q.list.len());
            (q.idx, from, q.list[from..to].to_vec(), target(&s, &q))
        };
        let rows = ids
            .iter()
            .map(|&id| {
                s.song(id)
                    .map(remote::song_json)
                    .unwrap_or_else(|| "null".into())
            })
            .collect::<Vec<_>>()
            .join(",");
        return Some(format!(
            r#"{{"at":{at},"from":{from},"rows":[{rows}],"target":"{stamp}","rev":"{}"}}"#,
            revision(&s)
        ));
    }
    browse(&s, path, query)
}

fn browse(s: &Snapshot, path: &str, query: &str) -> Option<String> {
    let lib = &s.library;
    let keys = &s.album_art;
    let rev = revision(s);
    if query_get(query, "rev").is_some_and(|value| value != rev) {
        return None;
    }
    let data = match path {
        "/api/artists" => remote::artists_json(lib),
        "/api/albums" => {
            let artist = match query_get(query, "artist") {
                Some(n) => Some(n.parse::<usize>().ok().filter(|&i| i < lib.artists.len())?),
                None => None,
            };
            remote::albums_json(lib, keys, artist)
        }
        "/api/search" => remote::search_json(lib, keys, &query_get(query, "q")?),
        "/api/songs" => {
            let from: usize = query_get(query, "from")
                .unwrap_or_else(|| "0".into())
                .parse()
                .ok()?;
            let songs = lib.songs.get(from..)?;
            let rows = songs
                .iter()
                .take(100)
                .map(remote::song_json)
                .collect::<Vec<_>>()
                .join(",");
            format!(r#"{{"rows":[{rows}],"total":{}}}"#, lib.songs.len())
        }
        _ => remote::album_json(lib, keys, path.strip_prefix("/api/album/")?.parse().ok()?)?,
    };
    Some(format!(r#"{{"rev":"{rev}","data":{data}}}"#))
}

fn playable(s: &Snapshot, id: i64) -> bool {
    s.song(id).is_some()
        && s.files
            .path
            .get(&id)
            .is_some_and(|p| !p.is_empty() && !s.files.undecodable.contains(p))
}

fn valid(s: &Snapshot, q: &Queue, a: &LibraryAction) -> bool {
    if a.revision != revision(s) {
        return false;
    }
    let fresh = || a.target.as_deref() == Some(target(s, q).as_str());
    match &a.cmd {
        Cmd::Play(ids, 0) | Cmd::Queue(ids, _) => matches!(ids.as_slice(), [id] if playable(s,*id)),
        Cmd::Jump(i) => fresh() && q.list.get(*i).is_some_and(|&id| playable(s, id)),
        Cmd::Like => {
            fresh() && s.now_id == q.now() && s.now_id.is_some_and(|id| s.song(id).is_some())
        }
        _ => false,
    }
}

fn prepare(path: &str, query: &str) -> Option<LibraryAction> {
    let s = crate::backend().snapshot();
    if !local(&s, source().0) {
        return None;
    }
    let a = parse(path, query)?;
    valid(&s, &crate::queue(), &a).then_some(a)
}

fn parse(path: &str, query: &str) -> Option<LibraryAction> {
    let id = || query_get(query, "id")?.parse::<i64>().ok();
    let cmd = match path {
        "/api/play" => Cmd::Play(vec![id()?], 0),
        "/api/queue" => Cmd::Queue(
            vec![id()?],
            match query_get(query, "next")?.as_str() {
                "1" => true,
                "0" => false,
                _ => return None,
            },
        ),
        "/api/jump" => Cmd::Jump(query_get(query, "at")?.parse().ok()?),
        "/api/like" => Cmd::Like,
        _ => return None,
    };
    Some(LibraryAction {
        revision: query_get(query, "rev")?,
        target: query_get(query, "target"),
        cmd,
    })
}

pub(super) fn apply(u: &mut Ui, s: &Snapshot, a: LibraryAction) -> i32 {
    if !local(s, u.live().0) || !valid(s, &u.q(), &a) {
        return 0;
    }
    u.phone_action(s, a.cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend, resume, ui::ACT_PLAY_INDEX};

    fn sample() -> Snapshot {
        // settings::fresh serializes these tests, but another test may have
        // left a tuner, receiver or media server owning the output.
        crate::fm::reset();
        crate::receiver::reset();
        crate::servers::reset();
        let library = Arc::new(cinder_ui::Library::sample());
        let files = backend::Files {
            song: backend::rows_of(&library),
            path: (1..=4).map(|i| (i, format!("/music/{i}.flac"))).collect(),
            ..Default::default()
        };
        Snapshot {
            library,
            files: Arc::new(files),
            lib: LoadState::Ready,
            now_id: Some(1),
            ..Default::default()
        }
    }

    #[test]
    fn browse_and_edit_the_players_queue() {
        let _turn = crate::settings::fresh();
        let s = sample();
        let mut u = Ui::new(None, Default::default());
        assert!(u.q().play(&[1, 2], 0, &s.files));
        let rev = revision(&s);
        let stamp = target(&s, &u.q());
        let request = |path, query: &str| parse(path, &format!("rev={rev}&{query}")).unwrap();
        assert!(browse(&s, "/api/songs", "from=0")
            .unwrap()
            .contains(r#""key":"1""#));
        assert!(browse(&s, "/api/songs", "from=-1").is_none());
        assert!(browse(&s, "/api/albums", "artist=999999").is_none());
        assert!(browse(&s, "/api/album/0", "rev=old").is_none());
        assert!(parse("/api/queue", "id=2&next=yes&rev=0").is_none());
        assert!(parse("/api/play", "id=2,3&rev=0").is_none());
        assert!(parse("/api/play", "id=2").is_none());
        let like = || request("/api/like", &format!("target={stamp}"));
        apply(&mut u, &s, like());
        assert!(matches!(u.cmds.pop(), Some(backend::Cmd::Like(1))));
        apply(&mut u, &s, request("/api/queue", "next=0&id=3"));
        apply(&mut u, &s, request("/api/queue", "next=1&id=4"));
        assert_eq!(u.q().list, [1, 4, 2, 3]);
        apply(&mut u, &s, like());
        assert!(u.cmds.is_empty());
        let jump = |stamp: &str| request("/api/jump", &format!("at=2&target={stamp}"));
        assert_eq!(apply(&mut u, &s, jump(&stamp)), 0);
        assert_eq!(u.q().idx, 0);
        let fresh = target(&s, &u.q());
        assert_eq!(apply(&mut u, &s, jump(&fresh)), ACT_PLAY_INDEX);
        let mut restored = Queue::default();
        restored.restore(resume::parse(&resume::encode(&u.q()), ""));
        assert_eq!(restored.list, [1, 4, 2, 3]);
        assert_eq!(restored.now(), Some(2));
        assert_eq!(
            apply(&mut u, &s, request("/api/play", "id=3")),
            ACT_PLAY_INDEX
        );
        assert_eq!(u.q().list, [3]);
    }

    #[test]
    fn dispatch_checks_again_after_a_handoff_or_rescan() {
        let _turn = crate::settings::fresh();
        let mut s = sample();
        let mut u = Ui::new(None, Default::default());
        let rev = revision(&s);
        let action = |id| parse("/api/play", &format!("rev={rev}&id={id}")).unwrap();
        assert!(valid(&s, &u.q(), &action(1)));
        assert!(!valid(&s, &u.q(), &action(5))); // no local path
        Arc::get_mut(&mut s.files)
            .unwrap()
            .undecodable
            .insert("/music/2.flac".to_string());
        assert!(!valid(&s, &u.q(), &action(2)));
        u.set_live((cinder_ui::live::AIRPLAY, true));
        assert_eq!(apply(&mut u, &s, action(1)), 0);
        u.set_live((0, false));
        // The tuner can take the output before the next shell live report.
        crate::fm::choose(
            crate::fm::Do::Tuner,
            0,
            Some(cinder_ui::fm5::TunerHit::Power),
        );
        assert!(crate::fm::on());
        assert_eq!(apply(&mut u, &s, action(1)), 0);
        crate::fm::reset();
        assert!(local(&s, 0));
        s.lib = LoadState::Loading;
        assert_eq!(apply(&mut u, &s, action(1)), 0);
        s.lib = LoadState::Ready;
        s.library_rev += 1;
        assert_eq!(apply(&mut u, &s, action(1)), 0);
        assert!(u.q().list.is_empty());
    }
}
