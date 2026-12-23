//! The alarm's sound and volume (Settings ▸ Clock and alarm). The shell knows the time and what is
//! heard; this picks what plays and keeps the alarm's level in memory, never in the file.

use crate::backend::Files;
use crate::shelf::Place;
use crate::sound_pages::ACT_AMBIENT;
use crate::ui::{ACT_NONE, ACT_PLAYPAUSE, ACT_PLAY_INDEX};
use crate::{settings, volume};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The two settings' keys: v0.5's own, so v0.4 leaves them in place.
pub const PLAY_KEY: &str = "v5_alarm_play";
pub const VOL_KEY: &str = "v5_alarm_vol";
/// The level a new alarm has, on the player's own 0..=120.
pub const VOL_DEFAULT: i32 = 40;
/// Seconds of quiet before what the alarm started counts as stopped: longer than between songs.
const QUIET: u32 = 5;
/// Seconds it may take to be heard at all.
const START: u32 = 30;

/// The level the alarm took the place of.
struct Hold {
    bt: bool,
    old: i32,
    set: i32,
    heard: bool,
    secs: u32,
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

fn hold() -> std::sync::MutexGuard<'static, Option<Hold>> {
    HOLD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which of the three "Play" is set to: the last song, the liked ones, a sound.
pub fn choice() -> usize {
    settings::num(PLAY_KEY, 0).clamp(0, 2) as usize
}

pub fn level() -> i32 {
    settings::num(VOL_KEY, VOL_DEFAULT).clamp(0, 120)
}

/// The setting the volume file must not take from memory: it holds the alarm's level.
pub fn held_key() -> Option<&'static str> {
    hold().as_ref().map(|h| volume::key_of(h.bt).0)
}

/// Put the old level back where it was taken from. False when none is held.
fn release() -> bool {
    let Some(h) = hold().take() else {
        return false;
    };
    settings::keep(volume::key_of(h.bt).0, &h.old.to_string());
    true
}

fn take_volume() {
    release();
    let bt = volume::on_bt();
    // Line out holds the jack's level.
    if volume::held() {
        return;
    }
    // A change still waiting for the buttons to be still is written now, with the old level.
    for c in volume::flush() {
        crate::backend().send(c);
    }
    let key = volume::key_of(bt).0;
    let old = settings::num(key, 0);
    let set = match bt {
        true => ((level() * 127 + 60) / 120).max(1),
        false => level(),
    };
    settings::keep(key, &set.to_string());
    let (heard, secs) = (false, 0);
    *hold() = Some(Hold {
        bt,
        old,
        set,
        heard,
        secs,
    });
}

/// A volume key: the level is the user's now. True when the alarm held this output's.
pub fn user_key(bt: bool) -> bool {
    let mut h = hold();
    let mine = h.as_ref().is_some_and(|h| h.bt == bt);
    if mine {
        *h = None;
    }
    mine
}

/// The headphones say their level. True: it is only the alarm's own coming back. Any other is the
/// user's, set on the headphones themselves.
pub fn echo(n: i32) -> bool {
    let echo = hold()
        .as_ref()
        .is_some_and(|h| h.bt && (n - h.set).abs() <= 2);
    if !echo {
        user_key(true);
    }
    echo
}

/// Line out ended with the plug: the jack's own level is about to be lowered, so it comes back
/// first. Without line out a plug changes nothing: someone may be putting earphones in to hear it.
pub fn jack_changed() {
    if hold().as_ref().is_some_and(|h| !h.bt) {
        release();
    }
}

/// The last song can play on: the action that does it.
fn last(files: &Files) -> Option<i32> {
    let mut q = crate::queue();
    if !q.loaded(files) {
        return None;
    }
    // A list made by adding songs to nothing has not started: ▶ starts it, so does the alarm.
    Some(match q.take_armed() && q.jump(0, files) {
        true => ACT_PLAY_INDEX,
        false => ACT_PLAYPAUSE,
    })
}

/// The liked songs, shuffled, as a list of their own: what played waits on the Shelf.
fn liked(liked: &BTreeSet<i64>, files: &Files) -> Option<i32> {
    let mut ids: Vec<i64> = liked
        .iter()
        .copied()
        .filter(|id| files.path.contains_key(id))
        .collect();
    let mut q = crate::queue();
    q.fisher(&mut ids);
    // Not the song already loaded first: that would only go on where it stopped.
    if ids.len() > 1 && q.now() == ids.first().copied() {
        ids.swap(0, 1);
    }
    let (ok, _) = q.play_from(Some(Place::Liked), &ids, 0, files);
    let kept = q.take_kept();
    ok.then_some(if kept { ACT_PLAYPAUSE } else { ACT_PLAY_INDEX })
}

/// The Soundscapes page's switch, on, for this run.
fn sound() -> i32 {
    settings::keep("ambient_on", "1");
    crate::sound_pages::audible_alone();
    ACT_AMBIENT
}

fn pick(liked_ids: &BTreeSet<i64>, files: &Files) -> i32 {
    match choice() {
        1 => liked(liked_ids, files).or_else(|| last(files)),
        2 => None,
        _ => last(files),
    }
    .unwrap_or_else(sound)
}

/// The alarm's time, with `audible` saying whether anything is heard. The answer is the shell's
/// action, 0 for none; the level to write is set before it returns.
#[no_mangle]
pub extern "C" fn cinder_alarm_fired(audible: libc::c_int) -> libc::c_int {
    if audible != 0 || crate::speakers::playing() == Some(true) {
        return ACT_NONE;
    }
    // Whatever holds the sound without making any lets go.
    if crate::speakers::playing().is_some() {
        crate::speakers::stop();
    }
    crate::receiver::end();
    crate::servers::end();
    let s = crate::backend().snapshot();
    let act = pick(&s.liked, &s.files);
    take_volume();
    act
}

/// Once a second: 1 when the old level has just been put back and wants writing.
#[no_mangle]
pub extern "C" fn cinder_alarm_watch(audible: libc::c_int) -> libc::c_int {
    let over = match hold().as_mut() {
        None => return 0,
        Some(h) if h.bt != volume::on_bt() => true,
        Some(h) if audible != 0 => {
            (h.heard, h.secs) = (true, 0);
            false
        }
        Some(h) => {
            h.secs += 1;
            h.secs >= if h.heard { QUIET } else { START }
        }
    };
    (over && release()) as libc::c_int
}

#[cfg(test)]
pub(crate) fn reset() {
    *hold() = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Cmd;
    use crate::queue::Queue;

    fn files(ids: &[i64]) -> Files {
        let path: std::collections::HashMap<_, _> =
            ids.iter().map(|&id| (id, format!("/m/{id}"))).collect();
        Files {
            path,
            ..Files::default()
        }
    }

    fn start() -> std::sync::MutexGuard<'static, ()> {
        let turn = settings::fresh();
        reset();
        *crate::queue() = Queue::default();
        volume::cinder_set_bt_route(0);
        volume::cinder_set_volume(90);
        volume::cinder_set_bt_volume(80);
        let _ = volume::flush();
        turn
    }

    fn set(key: &str, v: &str) {
        drop(settings::set(key, v));
    }

    fn jack() -> i32 {
        settings::cinder_get_volume()
    }

    fn bt() -> i32 {
        settings::cinder_get_bt_volume()
    }

    #[test]
    fn the_last_song_plays_on_and_nothing_loaded_is_the_sound() {
        let _turn = start();
        let f = files(&[1, 2, 3]);
        let none = BTreeSet::new();
        assert_eq!(pick(&none, &f), ACT_AMBIENT);
        assert!(settings::flag("ambient_on", false));
        crate::queue().play(&[1, 2, 3], 1, &f);
        assert_eq!(pick(&none, &f), ACT_PLAYPAUSE);
        assert_eq!(pick(&none, &files(&[9])), ACT_AMBIENT, "the card is out");
        let mut q = Queue::default();
        q.insert(&[2, 3], false);
        *crate::queue() = q;
        assert_eq!(pick(&none, &f), ACT_PLAY_INDEX, "an unstarted list");
        set(PLAY_KEY, "2");
        set("ambient", "3");
        assert_eq!(pick(&none, &f), ACT_AMBIENT);
        assert_eq!(settings::num("ambient", 0), 3, "the picked sound stays");
    }

    #[test]
    fn liked_songs_get_a_list_of_their_own_and_up_next_waits() {
        let _turn = start();
        set(PLAY_KEY, "1");
        let f = files(&[1, 2, 3, 4, 5, 6]);
        let likes: BTreeSet<i64> = [4, 5, 6, 99].into();
        for named in [None, Some(Place::Artist("A".into()))] {
            *crate::queue() = Queue::default();
            crate::queue().play_from(named.clone(), &[1, 2, 3], 0, &f);
            crate::queue().shuffle = false;
            assert_eq!(pick(&likes, &f), ACT_PLAY_INDEX);
            let q = crate::queue();
            assert!(!q.shuffle, "the Shuffle setting stays");
            assert_eq!((q.idx, q.next().len()), (0, 2));
            assert!(likes.contains(&q.now().unwrap()));
            let kept = named.unwrap_or(Place::UpNext);
            assert_eq!(q.parked.first().map(|p| &p.place), Some(&kept));
        }
        // With Shuffle on the liked list is still the one dealt here, and the flag stays.
        crate::queue().shuffle = true;
        assert_eq!(pick(&likes, &f), ACT_PLAY_INDEX);
        assert!(crate::queue().shuffle);
        assert_eq!(Place::parse(&Place::Liked.line()), Some(Place::Liked));
        // None liked, or none of them here: the last song.
        assert_eq!(pick(&BTreeSet::new(), &f), ACT_PLAYPAUSE);
        assert_eq!(pick(&[99].into(), &f), ACT_PLAYPAUSE);
    }

    #[test]
    fn something_heard_changes_nothing() {
        let _turn = start();
        assert_eq!(cinder_alarm_fired(1), 0);
        assert_eq!((jack(), held_key()), (90, None));
    }

    #[test]
    fn the_old_level_comes_back_when_what_it_started_stops() {
        let _turn = start();
        take_volume();
        assert_eq!((jack(), held_key()), (40, Some("volume")));
        // Not while it starts, not between two songs.
        let quiet = |n| (0..n).map(|_| cinder_alarm_watch(0)).sum::<i32>();
        assert_eq!(quiet(START - 1), 0);
        assert_eq!(cinder_alarm_watch(1), 0);
        assert_eq!(quiet(QUIET - 1), 0);
        assert_eq!(cinder_alarm_watch(1), 0);
        assert_eq!(quiet(QUIET - 1), 0);
        assert_eq!(quiet(1), 1, "paused, or the soundscape off");
        assert_eq!((jack(), held_key()), (90, None));
        // It never starts.
        take_volume();
        assert_eq!(quiet(START), 1);
        assert_eq!(jack(), 90);
        // Earphones go in while it plays: still its level.
        take_volume();
        assert_eq!(volume::cinder_line_out_jack_change(), 0);
        assert_eq!((jack(), held_key()), (40, Some("volume")));
        // With line out on, the user's own level is the one made safe, and stays so.
        volume::set_line_out(true);
        assert_eq!(volume::cinder_line_out_jack_change(), 1);
        assert_eq!((jack(), held_key()), (30, None));
        set("volume", "90");
        // The second alarm over a first still held takes the user's level, not the alarm's.
        take_volume();
        take_volume();
        release();
        assert_eq!(jack(), 90);
    }

    #[test]
    fn bluetooth_takes_the_same_share_and_is_put_back_there_when_it_drops() {
        let _turn = start();
        volume::cinder_set_bt_route(1);
        take_volume();
        assert_eq!((bt(), jack()), (42, 90));
        assert_eq!(cinder_alarm_watch(1), 0);
        // The headphones say what was just set: not the user's.
        volume::cinder_set_bt_volume(43);
        assert_eq!((bt(), held_key()), (42, Some("bt_volume127")));
        volume::cinder_set_bt_route(0);
        assert_eq!(cinder_alarm_watch(1), 1);
        assert_eq!((bt(), jack()), (80, 90), "its own level, not the jack's");
        set(VOL_KEY, "0");
        volume::cinder_set_bt_route(1);
        take_volume();
        assert_eq!(bt(), 1, "not silent");
        release();
    }

    #[test]
    fn a_volume_key_makes_the_level_the_users() {
        let _turn = start();
        take_volume();
        volume::step(true);
        assert_eq!((jack(), held_key()), (41, None));
        (0..50).for_each(|_| assert_eq!(cinder_alarm_watch(0), 0));
        assert_eq!(jack(), 41);
        // So does a button on the headphones.
        volume::cinder_set_bt_route(1);
        take_volume();
        volume::cinder_set_bt_volume(50);
        assert_eq!((bt(), held_key()), (50, None));
    }

    #[test]
    fn the_alarms_level_is_never_written() {
        let _turn = start();
        let dir = std::env::temp_dir().join(format!("app5-alarm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cinder_settings.conf");
        std::fs::write(&path, "volume=90\nbt_volume127=80\n").unwrap();
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        unsafe { settings::cinder_settings_load(c.as_ptr()) };
        take_volume();
        // Something else (the headphones, here) makes the volume write due.
        volume::cinder_set_bt_volume(70);
        let writes = volume::flush();
        assert_eq!(writes.len(), 1, "the other output's only");
        for c in writes {
            if let Cmd::Save(s) = c {
                s.write();
            }
        }
        let body = std::fs::read_to_string(&path).unwrap();
        assert!(body.contains("volume=90\n") && body.contains("bt_volume127=70"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn line_out_and_the_pages_slider_leave_the_volume() {
        let _turn = start();
        set(VOL_KEY, "7");
        assert_eq!(jack(), 90, "the setting is not the volume");
        volume::set_line_out(true);
        take_volume();
        assert_eq!((jack(), held_key()), (90, None));
        volume::set_line_out(false);
    }
}
