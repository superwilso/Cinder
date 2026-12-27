//! Speakers on the home network (PlayIt's `speakers`): Up Next played on a Sonos, a Chromecast or
//! any other UPnP renderer. The cast is `cinder_core::cast`, v0.4's: the player serves the files,
//! the speaker fetches them, and the player stays in charge. A page of Wi-Fi (`wifi.rs`).
//!
//! While a cast is on, the speaker's song, place and play state go to the backend where the
//! shell's reports would ([`tick`]), so Now Playing, the lyrics, the heart and the scrobbles follow
//! the speaker by themselves; the shell's own reports, of the paused player, are dropped
//! ([`muted`]). [`carry`] turns the actions a tap or a key asks for into the speaker's.

use crate::backend::Cmd as Back;
use crate::ui::{self, Ui};
use crate::{backend, queue, settings};
use cinder_core::cast::{self, Cmd, Speaker};
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The speakers ever found, "name|model;…", so a known one shows at once.
const KNOWN: &str = "v5_speakers";
const KEEP: usize = 12;
/// How long after a drag, a play or a pause the speaker's own report may still be the old one.
const SETTLE: Duration = Duration::from_millis(1500);
/// The player stops for the speaker. Never reaches the shell: [`carry`] makes it what does.
const ACT_HAND_OVER: i32 = -7;
/// One cast starts at a time, in the order they were asked for.
static START: Mutex<()> = Mutex::new(());
/// How long new songs wait for the same speaker's old Stop, on the cast's own thread. One that
/// takes longer is not answering at all, and is tried anyway.
const OLD_STOP: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Phase {
    #[default]
    Off,
    /// The songs are being looked up; the speaker has not been asked yet.
    Starting,
    On,
    /// Over: the player still holds its own old song, so its reports are dropped until it plays.
    Over,
}

#[derive(Default)]
struct Live {
    found: Vec<Speaker>,
    searching: bool,
    searched: bool,
    phase: Phase,
    /// The speaker the cast is for.
    to: String,
    /// Which start this is: one asked for later, or a Stop, calls an earlier one off.
    asked: u64,
    /// What the speaker was given, in order.
    ids: Vec<i64>,
    /// The queue change the speaker was last given.
    rev: u64,
    /// The last state handed to the backend: song, playing, second.
    sent: Option<(usize, bool, i64)>,
    settle: Option<Instant>,
    volume: Option<u32>,
    /// The volume under the finger on the page's slider, sent when it lifts.
    drag: Option<u32>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(0);
/// `phase` is not Off: the one check most calls need.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Bumped when something the page shows changed.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    f(LIVE.lock().unwrap().get_or_insert_with(Live::default))
}

fn change<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    let r = with(|s| {
        let r = f(s);
        BUSY.store(s.phase != Phase::Off, Ordering::SeqCst);
        r
    });
    REV.fetch_add(1, Ordering::SeqCst);
    r
}

fn phase() -> Phase {
    if !BUSY.load(Ordering::SeqCst) {
        return Phase::Off;
    }
    with(|s| s.phase)
}

/// A speaker has the music.
pub fn on() -> bool {
    phase() == Phase::On
}

/// The speaker's volume, 0..=100, while it has the music: the finger's while it drags.
pub fn level() -> Option<u32> {
    if !on() {
        return None;
    }
    with(|s| s.drag.or(s.volume))
}

/// Looking for speakers, or reaching one (the ring in the status bar).
pub fn busy() -> bool {
    with(|s| s.searching || s.phase == Phase::Starting)
}

/// Drop the shell's report of its own player. A cast that is over ends it when the player plays.
pub fn muted(playing: bool) -> bool {
    match phase() {
        Phase::Off => false,
        Phase::Over if playing => {
            change(|s| s.phase = Phase::Off);
            false
        }
        // Starting: the player is being paused; its place is the speaker's now.
        Phase::Over | Phase::On => true,
        Phase::Starting => !playing,
    }
}

/// Is the speaker playing, for the listen clock; None: the player has the music.
pub fn playing() -> Option<bool> {
    on().then(|| cast::status().playing)
}

fn known() -> Vec<(String, String)> {
    let v = settings::get(KNOWN).unwrap_or_default();
    v.split(';')
        .filter_map(|e| e.split_once('|'))
        .map(|(n, m)| (n.to_string(), m.to_string()))
        .collect()
}

fn keep(list: &[(String, String)]) -> Option<settings::Save> {
    let line: Vec<String> = list.iter().map(|(n, m)| format!("{n}|{m}")).collect();
    settings::set(KNOWN, &line.join(";"))
}

/// Found speakers join the known ones at the front, the oldest unseen ones go past [`KEEP`].
fn remember(found: &[Speaker]) -> Option<settings::Save> {
    let clean = |s: &str| s.replace(['|', ';', '\n', '\r'], " ");
    let mut list: Vec<(String, String)> = found
        .iter()
        .map(|s| (clean(&s.name), clean(&s.model)))
        .collect();
    let before = known();
    for k in &before {
        if !list.iter().any(|l| l.0 == k.0) {
            list.push(k.clone());
        }
    }
    list.truncate(KEEP);
    (list != before).then(|| keep(&list)).flatten()
}

/// The Wi-Fi page's tile.
pub fn tile_sub() -> String {
    with(|s| match s.phase {
        Phase::On | Phase::Starting => s.to.clone(),
        _ => match known().first() {
            Some(k) => k.0.clone(),
            None => text("Sonos, Chromecast, DLNA").to_string(),
        },
    })
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Do {
    /// Play on this speaker, or stop it when it plays.
    Speaker(String),
    /// Not answering: take it off the list.
    Forget(String),
    /// The music comes back to the player and goes on.
    Here,
    Search,
    /// The playing speaker's slider: dragged ([`drag_volume`]), not tapped.
    Volume,
}

pub fn rows() -> Vec<(Row, Option<Do>)> {
    let row = |label: &str, sub: &str, kind: Kind| Row {
        label: label.to_string(),
        sub: sub.to_string(),
        kind,
    };
    if crate::wifi::offline() {
        return vec![(
            row(text("Join a Wi-Fi network first"), "", Kind::Note),
            None,
        )];
    }
    let mut out = Vec::new();
    let known = known();
    with(|s| {
        for (name, model) in &known {
            let here = matches!(s.phase, Phase::On | Phase::Starting) && s.to == *name;
            let found = s.found.iter().any(|f| f.name == *name);
            let (sub, word, d) = if here {
                let sub = match (s.phase, s.sent) {
                    (Phase::Starting, _) | (_, None) => text("Connecting\u{2026}"),
                    (_, Some((_, p, _))) => text(["Paused", "Playing"][p as usize]),
                };
                (sub.to_string(), "Stop", Do::Speaker(name.clone()))
            } else if found {
                (model.clone(), "Play here", Do::Speaker(name.clone()))
            } else if s.searching || !s.searched {
                let sub = cinder_ui::ui_format!("{model}, looking for it", model = model);
                (sub, "Play here", Do::Speaker(name.clone()))
            } else {
                let sub = cinder_ui::ui_format!("{model}, not answering", model = model);
                (sub, "Forget", Do::Forget(name.clone()))
            };
            let card = Kind::Card(Glyph::Speaker, text(word).to_string(), here);
            out.push((row(name, &sub, card), Some(d)));
            if let Some(v) = s.volume.filter(|_| here && s.phase == Phase::On) {
                let v = s.drag.unwrap_or(v) as i32;
                let slider = Kind::Slider(0, 100, v, v.to_string());
                out.push((row(text("Volume"), "", slider), Some(Do::Volume)));
            }
        }
        if s.phase == Phase::On {
            let sub = text("The music goes on here, from the same place");
            let label = text("Play on this player");
            out.push((row(label, sub, Kind::Act(false)), Some(Do::Here)));
        }
        let note = match (s.searching, known.is_empty()) {
            (true, _) => text("Looking for speakers\u{2026}"),
            (_, true) => text("No speakers found. They must be on, and on the same network."),
            _ => text("Up Next plays on the speaker. The volume buttons set its volume."),
        };
        out.push((row(note, "", Kind::Note), None));
        if !s.searching {
            out.push((
                row(text("Look again"), "", Kind::Button(Chip::Off)),
                Some(Do::Search),
            ));
        }
    });
    out
}

/// The page opened: look, when nothing answered yet.
pub fn opened() {
    if !crate::wifi::offline() && with(|s| s.found.is_empty()) {
        search();
    }
}

fn search() {
    if change(|s| std::mem::replace(&mut s.searching, true)) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("cinder-ssdp".into())
        .stack_size(192 * 1024)
        .spawn(|| {
            let r = cast::discover(Duration::from_millis(3000));
            match &r {
                Ok(v) => eprintln!("cinder-app5: speakers: {} found", v.len()),
                Err(e) => eprintln!("cinder-app5: speakers: search failed: {e}"),
            }
            searched(r.unwrap_or_default());
        });
    if spawned.is_err() {
        searched(Vec::new());
    }
}

fn searched(found: Vec<Speaker>) {
    if let Some(save) = remember(&found) {
        backend().send(Back::Save(save));
    }
    change(|s| {
        // The one with the music is there, whether it answered this time or not.
        let on = s.found.iter().find(|f| f.name == s.to).cloned();
        let on = on.filter(|o| s.phase != Phase::Off && !found.iter().any(|f| f.av == o.av));
        (s.found, s.searching, s.searched) = (found, false, true);
        s.found.extend(on);
    });
}

/// Carry a tap out: the action for the shell.
pub fn choose(d: Do, u: &mut Ui) -> i32 {
    match d {
        Do::Volume => {}
        Do::Search => search(),
        Do::Forget(name) => {
            let mut list = known();
            list.retain(|k| k.0 != name);
            u.cmds.extend(keep(&list).map(Back::Save));
            change(|_| ());
        }
        Do::Here => {
            stop();
            return ui::ACT_PLAYPAUSE;
        }
        Do::Speaker(name) => {
            let (here, sp) = with(|s| {
                let here = matches!(s.phase, Phase::On | Phase::Starting) && s.to == name;
                (here, s.found.iter().find(|f| f.name == name).cloned())
            });
            if here {
                stop();
                return 0;
            }
            match sp {
                Some(sp) => return start(sp, u).unwrap_or(0),
                None => {
                    search();
                    u.say(text("Looking for speakers\u{2026}"));
                }
            }
        }
    }
    0
}

/// Cast Up Next to `sp`, from where the music is now: what the player must do for it. None: there
/// is nothing to cast.
fn start(sp: Speaker, u: &mut Ui) -> Option<i32> {
    let (ids, cur, pos, rev) = {
        let mut q = queue();
        q.handed();
        (q.list.clone(), q.idx, q.position_ms(), q.rev)
    };
    let Some(now) = ids.get(cur) else {
        u.say(text("Pick a song first"));
        return None;
    };
    // An audiobook keeps its place by the player's own reports.
    let path = u.snap.files.path.get(now);
    if path.is_some_and(|p| cinder_core::books::is_audiobook(p)) {
        u.say(text("Audiobooks play on the player only"));
        return None;
    }
    let db = crate::DB_PATH.lock().unwrap().clone()?;
    let name = sp.name.clone();
    let (here, asked) = change(|s| {
        let here = s.phase == Phase::Off;
        s.asked += 1;
        (s.phase, s.to, s.sent, s.rev) = (Phase::Starting, name.clone(), None, rev);
        s.drag = None;
        (here, s.asked)
    });
    // Thousands of songs, their files and covers: not on the screen's time.
    let spawned = std::thread::Builder::new()
        .name("cinder-cast-start".into())
        .spawn(move || {
            let songs = || {
                let db = cinder_db::Db::open(&db).map_err(|e| e.to_string())?;
                Ok(cast::songs_of(&db, &ids, cur))
            };
            reach(sp, asked, pos as i64, songs);
        });
    if spawned.is_err() {
        change(|s| s.phase = Phase::Off);
        return None;
    }
    // With the music already on a speaker the player is paused.
    let radio = u.live().0 == cinder_ui::live::RADIO;
    crate::receiver::end();
    // A server's song is the radio's stream: the stop is the radio's.
    if crate::servers::end() {
        return Some(crate::radio::ACT_STOP);
    }
    Some(if radio || (here && u.snap.playing) {
        ACT_HAND_OVER
    } else {
        0
    })
}

/// Start `asked` at `pos` ms, unless it has been called off.
fn reach(
    sp: Speaker,
    asked: u64,
    pos: i64,
    songs: impl FnOnce() -> Result<(Vec<cast::Song>, usize), String>,
) {
    let _one = START.lock().unwrap();
    let wanted = || with(|s| s.asked == asked);
    if !wanted() {
        return;
    }
    if cast::status().av == sp.av {
        // Arriving late, it would silence the new songs.
        cast::stop_within(OLD_STOP);
        if !wanted() {
            return;
        }
    }
    let name = sp.name.clone();
    let r = songs().and_then(|(songs, at)| {
        let given = songs.iter().map(|s| s.object_id).collect();
        cast::start(sp, songs, at, pos).map(|()| given)
    });
    match r {
        // Stopped while it was being reached.
        _ if !wanted() => cast::stop(),
        Ok(given) => {
            change(|s| (s.phase, s.ids) = (Phase::On, given));
            say(cinder_ui::ui_format!("Playing on {name}", name = name));
        }
        Err(e) => {
            eprintln!("cinder-app5: cast: could not start on {name}: {e}");
            over(pos, cast::status().dur_ms);
            say(cinder_ui::ui_format!("{name} did not answer", name = name));
        }
    }
}

fn say(words: String) {
    crate::with_ui(|u| {
        u.say(&words);
        0
    });
}

/// End the cast: the next ▶ goes on here, from the speaker's song and place.
pub(crate) fn stop() {
    // Read before asking: from then on the status is a cast that is going.
    let st = cast::status();
    let pos = match on() {
        true => st.pos_ms,
        false => queue().position_ms() as i64,
    };
    cast::ask_stop();
    over(pos, st.dur_ms);
}

/// The music is the player's again, paused at `pos_ms` of the song the speaker was on, which is
/// `dur_ms` long.
fn over(pos_ms: i64, dur_ms: i64) {
    {
        let mut q = queue();
        q.moved_to(pos_ms as i32);
        q.rearm();
    }
    change(|s| {
        s.asked += 1;
        (s.phase, s.sent, s.drag) = (Phase::Over, None, None);
    });
    backend().send(report(pos_ms, dur_ms, false));
}

/// The player takes a list of its own: no speaker, and nothing held back.
pub fn let_go() {
    cast::ask_stop();
    change(|s| {
        s.asked += 1;
        (s.phase, s.sent, s.drag) = (Phase::Off, None, None);
    });
}

fn report(pos: i64, dur: i64, playing: bool) -> Back {
    Back::Position {
        cur_ms: pos as i32,
        total_ms: dur as i32,
        playing,
    }
}

/// What an action a tap or a key asks for becomes while a speaker has the music.
pub fn carry(u: &mut Ui, act: i32) -> i32 {
    if act == ACT_HAND_OVER {
        return match u.live().0 {
            cinder_ui::live::RADIO => crate::radio::ACT_STOP,
            _ => ui::ACT_PLAYPAUSE,
        };
    }
    if act == ui::ACT_PLAY_INDEX {
        // Songs picked during a cast go to the speaker, and for a while after it played to the
        // end (#67).
        let to = match phase() {
            Phase::On => Some(cast::status().av),
            Phase::Starting => with(|s| {
                s.found
                    .iter()
                    .find(|f| f.name == s.to)
                    .map(|f| f.av.clone())
            }),
            _ => cast::linger(),
        };
        let sp = with(|s| to.and_then(|av| s.found.iter().find(|f| f.av == av).cloned()));
        let at = queue().take_seek();
        queue().start_at(at);
        return match sp.and_then(|sp| start(sp, u)) {
            Some(ACT_HAND_OVER) => carry(u, ACT_HAND_OVER),
            Some(act) => act,
            None => {
                if phase() != Phase::Off {
                    let_go();
                }
                act
            }
        };
    }
    // A live source has its own transport, cast or no cast.
    if u.live().0 != 0 {
        return act;
    }
    if !on() {
        return act;
    }
    let cmd = match act {
        ui::ACT_PLAYPAUSE => {
            let playing = !cast::status().playing;
            u.cmds.push(report(
                cast::status().pos_ms,
                cast::status().dur_ms,
                playing,
            ));
            Cmd::Toggle
        }
        ui::ACT_NEXT => Cmd::Next,
        ui::ACT_PREV => Cmd::Prev,
        _ => return act,
    };
    cast::send(cmd);
    change(|s| s.settle = Some(Instant::now()));
    0
}

/// A volume key while a speaker has the music. False: it is the player's.
pub fn volume(u: &mut Ui, up: bool) -> bool {
    if !on() {
        return false;
    }
    let step = if up { 2 } else { -2 };
    cast::send(Cmd::Vol(step));
    let (name, v) = change(|s| {
        s.volume = s.volume.map(|v| (v as i32 + step).clamp(0, 100) as u32);
        (s.to.clone(), s.volume)
    });
    if let Some(v) = v {
        u.say(&cinder_ui::ui_format!(
            "{name}, volume {v}",
            name = name,
            v = v
        ));
    }
    true
}

/// The page's slider is under the finger, at `v`.
pub fn drag_volume(v: i32) {
    change(|s| {
        if s.phase == Phase::On {
            s.drag = Some(v.clamp(0, 100) as u32);
        }
    });
}

/// The finger lifted: one step there from what the speaker last said.
pub fn drop_volume() {
    if let Some(step) = dropped() {
        cast::send(Cmd::Vol(step));
    }
}

/// The step that is, if the drag changed anything.
fn dropped() -> Option<i32> {
    change(|s| {
        let to = s.drag.take()?;
        let step = to as i32 - s.volume? as i32;
        if step == 0 {
            return None;
        }
        // The speaker's next report may still be the old one.
        (s.volume, s.settle) = (Some(to), Some(Instant::now()));
        Some(step)
    })
}

/// The bar was dragged to `ms`. False: it is the player's song.
pub fn seek(ms: i32) -> bool {
    if !on() {
        return false;
    }
    cast::send(Cmd::Seek(ms as i64));
    change(|s| s.settle = Some(Instant::now()));
    true
}

/// The speaker's state to the backend, and Up Next's changes to the speaker. Cheap when no cast is
/// on; called every frame and once a second with the screen off.
pub fn tick() {
    if !on() {
        return;
    }
    let st = cast::status();
    if !st.on {
        // Played to the end: ▶ plays the last song again, not its last second.
        let ended = st.note == cast::PLAYED_TO_THE_END;
        over(if ended { 0 } else { st.pos_ms }, st.dur_ms);
        if st.note == cast::PLAYED_TO_THE_END {
            say(cinder_ui::ui_format!(
                "Played to the end. Songs you play in the next 10 minutes go to {name}",
                name = st.speaker
            ));
        } else if !st.note.is_empty() {
            say(st.note);
        }
        return;
    }
    let snap = backend().snapshot();
    // The list and the index into it belong together: both under this lock (see [`edits`]).
    let (song, moved) = with(|s| {
        let st = cast::status();
        let state = (st.index, st.playing, st.pos_ms / 1000);
        let settled = s.settle.is_none_or(|t| t.elapsed() > SETTLE);
        let song = s.sent.is_none_or(|w| w.0 != st.index);
        let moved = song || (settled && s.sent != Some(state));
        if moved || (settled && s.volume != st.volume) {
            (s.sent, s.volume) = (Some(state), st.volume);
            REV.fetch_add(1, Ordering::SeqCst);
        }
        (song.then(|| s.ids.get(st.index).copied()).flatten(), moved)
    });
    if let Some((id, uri)) = song.and_then(|id| Some((id, snap.files.path.get(&id)?.clone()))) {
        let (before, after) = {
            let mut q = queue();
            let before = q.rev;
            q.started(id, &snap.files);
            (before, q.rev)
        };
        with(|s| {
            if s.rev == before {
                s.rev = after;
            }
        });
        backend().send(Back::NowPlaying {
            uri,
            progress: 0.0,
            playing: st.playing,
            battery: snap.battery,
        });
    }
    if moved {
        queue().moved_to(st.pos_ms as i32);
        crate::resume_save(!st.playing);
        backend().send(report(st.pos_ms, st.dur_ms, st.playing));
    }
    edits();
}

/// Up Next was edited: the speaker gets the new list, after the song it plays.
fn edits() {
    let given = with(|s| s.rev);
    let (rev, ids, cur) = {
        let mut q = queue();
        if q.rev == given {
            return;
        }
        q.handed();
        (q.rev, q.list.clone(), q.idx)
    };
    let on_now = |s: &Live| s.ids.get(cast::status().index).copied();
    let (same, asked, was) = with(|s| {
        s.rev = rev;
        (s.ids == ids, s.asked, on_now(s))
    });
    let Some(db) = crate::DB_PATH.lock().unwrap().clone().filter(|_| !same) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("cinder-cast-edit".into())
        .spawn(move || {
            let Ok(db) = cinder_db::Db::open(&db) else {
                return;
            };
            let (songs, at) = cast::songs_of(&db, &ids, cur);
            let given: Vec<i64> = songs.iter().map(|s| s.object_id).collect();
            with(|s| {
                // A newer edit is on its way, or the cast is another one.
                if s.asked != asked || s.rev != rev {
                    return;
                }
                if on_now(s) != was {
                    s.rev = 0; // it went on to the next song meanwhile: once more, from there
                    return;
                }
                if cast::replace(songs, at) {
                    s.ids = given;
                    if let Some(w) = s.sent.as_mut() {
                        w.0 = at;
                    }
                }
            });
        });
}

/// A known speaker playing at `volume`, or (None) no speaker at all, for the pictures and taps.
#[cfg(test)]
pub(crate) fn playing_for_test(volume: Option<u32>) {
    *LIVE.lock().unwrap() = None;
    BUSY.store(false, Ordering::SeqCst);
    if volume.is_some() {
        settings::remember(KNOWN, "Living Room|Sonos One");
        change(|s| {
            (s.phase, s.to) = (Phase::On, "Living Room".into());
            (s.sent, s.volume) = (Some((0, true, 0)), volume);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cast::test_support::{set_status_for_test, E2E};

    fn sonos() -> Speaker {
        Speaker {
            name: "Living Room".into(),
            model: "Sonos One".into(),
            av: "http://127.0.0.1:1/av".into(),
            rc: None,
        }
    }

    fn status(index: usize, playing: bool, pos_ms: i64, on: bool, note: &str) {
        set_status_for_test(Some(cast::Status {
            on,
            index,
            playing,
            pos_ms,
            dur_ms: 60_000,
            volume: Some(20),
            note: note.into(),
            speaker: "Living Room".into(),
            av: sonos().av,
            gen: 1,
        }));
    }

    fn files() -> backend::Files {
        let mut f = backend::Files::default();
        for id in 1..=4 {
            f.path.insert(id, format!("/contents/MUSIC/{id}.flac"));
        }
        f
    }

    #[test]
    fn a_speaker_has_the_transport_until_it_ends_and_the_player_goes_on_from_there() {
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        *queue() = Default::default();
        assert!(queue().play(&[1, 2, 3], 0, &files()));
        let mut u = Ui::new(None, crate::queue_cell().clone());
        // Not on: everything is the player's.
        assert_eq!(carry(&mut u, ui::ACT_NEXT), ui::ACT_NEXT);
        assert!(!volume(&mut u, true) && !seek(5) && !muted(false));
        status(0, true, 10_000, true, "");
        change(|s| {
            (s.phase, s.to, s.ids) = (Phase::On, "Living Room".into(), vec![1, 2, 3]);
            (s.found, s.rev) = (vec![sonos()], queue().rev);
        });
        // The paused player's reports are not the music's.
        assert!(muted(false) && muted(true));
        assert_eq!(playing(), Some(true));
        for act in [ui::ACT_NEXT, ui::ACT_PREV, ui::ACT_PLAYPAUSE] {
            assert_eq!(carry(&mut u, act), 0, "the speaker's, not the shell's");
        }
        assert_eq!(carry(&mut u, ui::ACT_REPEAT), ui::ACT_REPEAT);
        with(|s| s.settle = None);
        tick();
        assert_eq!(queue().position_ms(), 10_000);
        assert!(volume(&mut u, true));
        assert_eq!(with(|s| s.volume), Some(22));
        // FM on the jack keeps its own keys.
        u.set_live((cinder_ui::live::FM, true));
        assert_eq!(carry(&mut u, ui::ACT_PLAYPAUSE), ui::ACT_PLAYPAUSE);
        u.set_live((0, false));
        // The speaker stops by itself: the next ▶ hands the list over from its place.
        status(0, false, 31_000, false, "Living Room stopped answering");
        tick();
        assert!(muted(false), "still the player's old song");
        assert_eq!(queue().position_ms(), 31_000);
        assert!(queue().take_resume(&files()));
        assert_eq!(queue().pending.len(), 3);
        assert_eq!(carry(&mut u, ui::ACT_PLAYPAUSE), ui::ACT_PLAYPAUSE);
        assert!(
            !muted(true) && !muted(false),
            "the player plays: its own again"
        );
        set_status_for_test(None);
        *LIVE.lock().unwrap() = None;
        BUSY.store(false, Ordering::SeqCst);
    }

    #[test]
    fn known_speakers_stay_listed_and_can_be_forgotten() {
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        searched(vec![sonos()]);
        let r = rows();
        assert_eq!(
            (r[0].0.label.as_str(), r[0].0.sub.as_str()),
            ("Living Room", "Sonos One")
        );
        assert_eq!(r[0].1, Some(Do::Speaker("Living Room".into())));
        assert_eq!(tile_sub(), "Living Room");
        // Off the network: it says so, and the card takes it away.
        searched(vec![]);
        let r = rows();
        assert_eq!(r[0].0.sub, "Sonos One, not answering");
        let mut u = Ui::new(None, crate::queue_cell().clone());
        assert_eq!(choose(r[0].1.clone().unwrap(), &mut u), 0);
        assert_eq!(known(), vec![]);
        // Nothing to play: nothing starts.
        *queue() = Default::default();
        searched(vec![sonos()]);
        choose(Do::Speaker("Living Room".into()), &mut u);
        assert!(!busy() && !on());
        *LIVE.lock().unwrap() = None;
    }

    #[test]
    fn a_speaker_that_does_not_answer_never_holds_the_screen() {
        use cast::test_support::fake_song;
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        *queue() = Default::default();
        assert!(queue().play(&[1, 2], 0, &files()));
        let dir = std::env::temp_dir().join(format!("cinder-app5-hung-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Takes the connection and says nothing until told to go.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let sp = Speaker {
            av: format!("http://{}/av", l.local_addr().unwrap()),
            ..sonos()
        };
        let (go, gone) = std::sync::mpsc::channel::<()>();
        let speaker = std::thread::spawn(move || {
            let c = l.accept();
            let _ = gone.recv();
            drop((c, l));
        });
        let songs = || Ok((vec![fake_song(&dir, 1), fake_song(&dir, 2)], 0));
        let mut u = Ui::new(None, crate::queue_cell().clone());
        for (asked, stops) in [(1, true), (2, false)] {
            change(|s| (s.asked, s.phase) = (asked, Phase::Starting));
            reach(sp.clone(), asked, 0, songs);
            assert!(on());
            // The speaker's last report.
            cast::set_status(cast::status().gen, |s| s.pos_ms = 31_000);
            let t0 = Instant::now();
            if stops {
                assert_eq!(choose(Do::Here, &mut u), ui::ACT_PLAYPAUSE);
                assert_eq!((phase(), queue().position_ms()), (Phase::Over, 31_000));
            } else {
                let_go();
                assert_eq!(phase(), Phase::Off);
            }
            let held = t0.elapsed();
            assert!(held < Duration::from_millis(200), "held {held:?}");
            tick();
        }
        drop(go);
        speaker.join().unwrap();
        cast::stop();
        assert!(!cast::active());
        let _ = std::fs::remove_dir_all(&dir);
        *LIVE.lock().unwrap() = None;
        BUSY.store(false, Ordering::SeqCst);
    }

    #[test]
    fn the_volume_slider_sends_one_step_from_what_the_speaker_said_last() {
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        *queue() = Default::default();
        searched(vec![sonos()]);
        let slider = || {
            rows().into_iter().find_map(|(r, d)| match r.kind {
                Kind::Slider(0, 100, v, words) => {
                    assert_eq!((d, words), (Some(Do::Volume), v.to_string()));
                    Some(v)
                }
                _ => None,
            })
        };
        let report = |v| {
            set_status_for_test(Some(cast::Status {
                volume: Some(v),
                ..cast::Status {
                    on: true,
                    playing: true,
                    av: sonos().av,
                    gen: 1,
                    ..Default::default()
                }
            }));
            tick();
        };
        status(0, true, 0, true, "");
        change(|s| (s.phase, s.to) = (Phase::On, "Living Room".into()));
        assert_eq!(slider(), None, "no volume known");
        report(34);
        assert_eq!(slider(), Some(34));
        // The row under the speaker's, which no longer says the volume itself.
        let r = rows();
        assert_eq!(
            (r[0].0.sub.as_str(), r[1].0.label.as_str()),
            ("Playing", "Volume")
        );
        for (from, to) in [(34, 100), (100, 0), (0, 100)] {
            drag_volume((from + to) / 2);
            drag_volume(to);
            assert_eq!(dropped(), Some(to - from));
            assert_eq!(dropped(), None, "one step a drag");
            assert_eq!(slider(), Some(to));
        }
        drag_volume(100);
        assert_eq!(dropped(), None, "no change");
        // A report during the drag leaves the thumb, and is what the step is from.
        with(|s| s.settle = None);
        drag_volume(60);
        report(40);
        assert_eq!(slider(), Some(60));
        assert_eq!(dropped(), Some(20));
        // Just after, the old one may still come; later the speaker's wins.
        report(40);
        assert_eq!(slider(), Some(60));
        with(|s| s.settle = None);
        report(45);
        assert_eq!(slider(), Some(45));
        // It stops under the finger.
        drag_volume(80);
        status(0, false, 0, false, "");
        tick();
        assert_eq!((slider(), dropped()), (None, None));
        drag_volume(70);
        assert_eq!(dropped(), None, "gone");
        set_status_for_test(None);
        *LIVE.lock().unwrap() = None;
        BUSY.store(false, Ordering::SeqCst);
    }

    /// The review of 12-23: a Stop that takes longer than a second landed after the new song's Play.
    #[test]
    fn new_songs_wait_for_a_slow_speakers_old_stop() {
        use cast::test_support::{fake_song, slow_speaker};
        use std::sync::{atomic::AtomicU64, Arc};
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        *queue() = Default::default();
        let dir = std::env::temp_dir().join(format!("cinder-app5-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let slow = Arc::new(AtomicU64::new(1_600));
        let sp = Speaker {
            av: slow_speaker(log.clone(), slow.clone()),
            ..sonos()
        };
        let songs = || Ok((vec![fake_song(&dir, 1)], 0));
        let plays = |n: usize| {
            let t0 = Instant::now();
            while log.lock().unwrap().iter().filter(|a| *a == "Play").count() < n {
                assert!(t0.elapsed() < Duration::from_secs(5), "no Play");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        change(|s| (s.asked, s.phase) = (1, Phase::Starting));
        reach(sp.clone(), 1, 0, songs);
        plays(1);
        stop();
        let asked = change(|s| {
            s.asked += 1;
            s.phase = Phase::Starting;
            s.asked
        });
        reach(sp, asked, 0, songs);
        plays(2);
        // Time for a Stop sent before the Play to land after it.
        std::thread::sleep(Duration::from_millis(1_000));
        let did = log.lock().unwrap().clone();
        let last = |w: &str| did.iter().rposition(|a| a == w);
        assert!(
            last("Stop").is_some() && last("Stop") < last("Play"),
            "{did:?}"
        );
        slow.store(0, Ordering::SeqCst);
        cast::stop();
        let _ = std::fs::remove_dir_all(&dir);
        *LIVE.lock().unwrap() = None;
        BUSY.store(false, Ordering::SeqCst);
    }

    /// Two songs on a speaker, from the first request to the end of the list.
    #[test]
    fn a_cast_moves_up_next_along_and_ends_with_the_list_back() {
        use cast::test_support::{fake_song, fake_sonos};
        use std::sync::{atomic::AtomicUsize, Arc};
        // The shell-call tests read the same player: not while a cast mutes it.
        let _shell = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = E2E.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        *LIVE.lock().unwrap() = None;
        *queue() = Default::default();
        assert!(queue().play(&[1, 2], 0, &files()));
        let dir = std::env::temp_dir().join(format!("cinder-app5-cast-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        let sp = Speaker {
            av: fake_sonos(loads.clone()),
            ..sonos()
        };
        let songs = || Ok((vec![fake_song(&dir, 1), fake_song(&dir, 2)], 0));
        change(|s| (s.asked, s.phase) = (7, Phase::Starting));
        reach(sp.clone(), 6, 0, songs);
        assert_eq!(phase(), Phase::Starting, "an earlier one, called off");
        reach(sp, 7, 0, songs);
        assert!(on());
        // The file map the backend would have: the songs' own.
        let (t0, mut seen) = (Instant::now(), Vec::new());
        while on() && t0.elapsed() < Duration::from_secs(30) {
            tick();
            if let Some((i, ..)) = with(|s| s.sent) {
                if seen.last() != Some(&i) {
                    seen.push(i);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!((seen, loads.load(Ordering::SeqCst)), (vec![0, 1], 2));
        assert_eq!((phase(), queue().position_ms()), (Phase::Over, 0));
        // Nothing to call: it says so and the list stays.
        change(|s| (s.asked, s.phase) = (8, Phase::Starting));
        reach(sonos(), 8, 5_000, || Err("no library".into()));
        assert_eq!((phase(), queue().position_ms()), (Phase::Over, 5_000));
        cast::stop();
        let _ = std::fs::remove_dir_all(&dir);
        *LIVE.lock().unwrap() = None;
        BUSY.store(false, Ordering::SeqCst);
    }
}
