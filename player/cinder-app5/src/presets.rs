//! Sound ▸ Presets: the sounds kept under a name, the one an album brings, and the A/B compare.
//! The file's lines are v0.4's (`preset1_eq=`, `bank_eq=`, `setup=`, `album_sound=`,
//! `album_prev_eq=`, `profile_follow=`), so a rollback finds every one of them.
//!
//! The sound that plays is the ordinary settings (`eq=`, `sound=`, …): loading a preset writes
//! those, and the shell applies the whole chain for one `ACT_SOUND`.

use crate::backend::{LoadState, Snapshot};
use crate::settings::{self, Save, ALBUM_SOUND};
use crate::sound::{Do, ACT_SOUND};
use cinder_ui::i18n::text;
use cinder_ui::parts5::Chip;
use cinder_ui::presets::{clean_name, name as shown_name, MAX};
use cinder_ui::profile::letter;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::setup::{SoundSetup, FOLLOW_ALL};
use cinder_ui::ui_format;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

/// What the rows do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// A tile: that preset, or the sound as it is now.
    Load,
    Save,
    Rename,
    Delete,
    /// The playing album brings this preset.
    Album,
    /// The playing song brings this preset, ahead of its album's (v0.4's per-song sound).
    Song,
    /// A or B.
    Side,
    Copy,
    /// Mono, the linear amplifier and the DAC EQ travel with a sound.
    Jack,
}

// ── Sounds ─────────────────────────────────────────────────────────────────────────────────────

/// The settings a sound is made of: its line's key, and the setting that plays.
const LIVE: [(&str, &str); 11] = [
    ("eq", "eq"),
    ("sound", "sound"),
    ("balance", "balance100"),
    ("vpt_mode", "vpt_mode"),
    ("dc_type", "dc_type"),
    ("adv", "adv"),
    ("dsee_mode", "dsee_mode"),
    ("vinyl_type", "vinyl_type"),
    ("tone", "tone"),
    ("mono", "mono"),
    ("dac_eq", "dac_eq"),
];
/// The linear amplifier's bit of `adv`; a sound has it on a line of its own.
const AMP: u8 = 1 << 5;

/// No line is a flat curve here, as everywhere in v0.5.
fn flat() -> SoundSetup {
    SoundSetup {
        eq_preset: 0,
        eq_bands: [0; 10],
        ..SoundSetup::default()
    }
}

/// The sound as it is now.
pub fn now() -> SoundSetup {
    let mut s = flat();
    for (line, key) in LIVE {
        if let Some(v) = settings::get(key) {
            s.line(line, &v);
        }
    }
    s.linear_amp = crate::sound::bits("adv") & AMP != 0;
    s.in_range()
}

/// The write that makes `s` the sound that plays.
fn play(s: &SoundSetup) -> Vec<(String, String)> {
    let body = s.in_range().body("");
    let of = |line: &str| {
        let all = body.lines().filter_map(|l| l.split_once('='));
        all.filter(|l| l.0 == line)
            .map(|l| l.1)
            .next()
            .unwrap_or("")
    };
    LIVE.iter()
        .map(|(line, key)| {
            let amp = if s.linear_amp { AMP } else { 0 };
            let v = match *line {
                "adv" => (s.adv_bits() | amp).to_string(),
                line => of(line).to_string(),
            };
            (key.to_string(), v)
        })
        .collect()
}

/// A saved one, if the file has it, and its name's line.
fn saved(prefix: &str) -> Option<(SoundSetup, String)> {
    let (mut s, mut seen, mut name) = (flat(), false, String::new());
    for (k, v) in settings::group(prefix) {
        match k == "name" {
            true => name = v,
            false => seen |= s.line(&k, &v),
        }
    }
    // `preset` is v0.4's mark on its EQ page. v0.5 tells a curve by its bands.
    seen.then(|| (s.in_range(), name))
}

fn lines(body: &str) -> Vec<(String, String)> {
    let all = body.lines().filter_map(|l| l.split_once('='));
    all.map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn presets() -> Vec<(SoundSetup, String)> {
    let all = (1..=MAX).filter_map(|n| saved(&format!("preset{n}_")));
    all.collect()
}

/// Write the whole list again: a preset's number is its place in it.
fn keep(all: &[(SoundSetup, String)]) -> Option<Save> {
    let mut new = Vec::new();
    for (i, (s, name)) in all.iter().enumerate() {
        let prefix = format!("preset{}_", i + 1);
        new.extend(lines(&s.body(&prefix)));
        if !name.is_empty() {
            new.push((format!("{prefix}name"), name.clone()));
        }
    }
    let old = settings::group("preset").into_iter();
    settings::put(new, old.map(|(k, _)| format!("preset{k}")).collect())
}

fn follow_bits() -> u8 {
    settings::num("profile_follow", 0) as u8 & FOLLOW_ALL
}

/// `s` with what is not saved with a sound as it is now.
fn shared(mut s: SoundSetup, live: &SoundSetup) -> SoundSetup {
    s.share_unfollowed(live, follow_bits());
    s
}

/// The one loaded last: two presets can hold the same sound.
static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The preset that plays, if one does.
fn current(all: &[(SoundSetup, String)]) -> Option<usize> {
    let live = now();
    let same = |p: &(SoundSetup, String)| {
        let p = shared(p.0, &live);
        let eq_preset = live.eq_preset;
        SoundSetup { eq_preset, ..p } == live
    };
    let last = LAST.load(SeqCst);
    match all.get(last).is_some_and(same) {
        true => Some(last),
        false => all.iter().position(same),
    }
}

fn names(all: &[(SoundSetup, String)]) -> Vec<String> {
    all.iter().map(|p| p.1.clone()).collect()
}

/// The preset that plays, by name; else nothing.
pub fn word() -> String {
    let all = presets();
    current(&all).map_or(String::new(), |i| shown_name(&names(&all), i))
}

// ── An album's own sound ───────────────────────────────────────────────────────────────────────

/// What plays, as `album_sound=` knows it: the album's key and name, and the song's key.
#[derive(Clone, Default)]
struct Playing {
    album: String,
    title: String,
    song: String,
    /// The entry the sound was last taken from.
    from: Option<String>,
    /// The sound before a preset was tapped during this album.
    before: Option<SoundSetup>,
}
static PLAYING: Mutex<Option<Playing>> = Mutex::new(None);
/// The sound changed without a tap: the shell asks once (`cinder_take_profile_apply`).
static MOVED: AtomicBool = AtomicBool::new(false);

pub fn take_moved() -> bool {
    MOVED.swap(false, SeqCst)
}

/// `(key, preset's number)`.
fn albums() -> Vec<(String, usize)> {
    let v = settings::get(ALBUM_SOUND).unwrap_or_default();
    let all = v.split('\n').filter_map(|l| l.split_once('\t'));
    all.filter_map(|(n, k)| Some((k.to_string(), n.parse().ok()?)))
        .collect()
}

fn keep_albums(all: &[(String, usize)]) -> Option<Save> {
    let v: Vec<String> = all.iter().map(|(k, n)| format!("{n}\t{k}")).collect();
    match v.is_empty() {
        true => settings::put(vec![], vec![ALBUM_SOUND.into()]),
        false => settings::set(ALBUM_SOUND, &v.join("\n")),
    }
}

/// The preset of an entry that is there.
fn number(of: &str) -> Option<usize> {
    let n = albums().into_iter().find(|(k, _)| k == of)?.1;
    (1..=presets().len()).contains(&n).then_some(n)
}

const BEFORE: &str = "album_prev_";

/// Keep the sound an album's preset takes over from, once.
fn keep_before(s: &SoundSetup) -> Option<Save> {
    match saved(BEFORE) {
        Some(_) => None,
        None => settings::put(lines(&s.body(BEFORE)), vec![]),
    }
}

/// Put back the sound from before an album's preset, if one took over.
fn put_back() -> Option<Save> {
    let (s, _) = saved(BEFORE)?;
    let gone = settings::group(BEFORE).into_iter();
    let gone = gone.map(|(k, _)| format!("{BEFORE}{k}")).collect();
    settings::put(play(&shared(s, &now())), gone)
}

/// The song changed (or the library came). An album or a song with a preset brings it, one without
/// puts the sound from before back, and an album's songs after the first change nothing. The
/// answer is the writes, and what to say.
pub fn follow(s: &Snapshot) -> (Vec<Save>, Option<String>) {
    let none = (vec![], None);
    if s.lib != LoadState::Ready || !settings::loaded() {
        return none;
    }
    // v0.4's keys: an album by its name and artist, as a rescan renumbers its ids; a song's entry
    // starts with \u{1e}. A line has no line end in it and the file drops spaces at its end.
    let line = |k: String| k.replace('\n', " ").trim_end().to_string();
    let song = s.now_id.and_then(|id| s.song(id));
    let new = song.map_or(Playing::default(), |t| Playing {
        album: line(format!("{}\u{1f}{}", t.art, t.group_artist())),
        title: t.art.clone(),
        song: line(format!(
            "\u{1e}{}\u{1f}{}\u{1f}{}",
            t.title, t.artist, t.art
        )),
        ..Playing::default()
    });
    let own = number(&new.song);
    let n = own.or_else(|| number(&new.album));
    let from = if own.is_some() { &new.song } else { &new.album }.clone();
    let mut g = PLAYING.lock().unwrap();
    let was = g.take().unwrap_or_default();
    let (same, still) = (
        was.from.as_ref() == Some(&from),
        was.album == new.album && !new.album.is_empty(),
    );
    *g = Some(Playing {
        from: Some(from),
        before: was.before.filter(|_| still),
        ..new
    });
    drop(g);
    if same {
        return none;
    }
    let mut out = Vec::new();
    let words = match n {
        Some(n) => {
            let all = presets();
            out.extend(keep_before(&now()));
            out.extend(load(&all, n - 1));
            let name = shown_name(&names(&all), n - 1);
            Some(match own {
                Some(_) => ui_format!("{name} for this song", name = name),
                None => ui_format!("{name} for this album", name = name),
            })
        }
        None => {
            out.extend(put_back());
            None
        }
    };
    MOVED.fetch_or(!out.is_empty(), SeqCst);
    (out, words)
}

/// Make preset `i` the sound that plays.
fn load(all: &[(SoundSetup, String)], i: usize) -> Vec<Save> {
    let mut out = crate::sound_pages::pin_jack_eq();
    if let Some(p) = all.get(i) {
        LAST.store(i, SeqCst);
        out.extend(settings::put(play(&shared(p.0, &now())), vec![]));
    }
    out
}

// ── The page ───────────────────────────────────────────────────────────────────────────────────

fn side() -> usize {
    (settings::num("setup", 0) & 1) as usize
}

fn other() -> SoundSetup {
    shared(saved("bank_").map_or_else(flat, |b| b.0), &now())
}

pub fn rows() -> Vec<(Row, Do)> {
    let mut out = Vec::new();
    let mut put = |label: &str, sub: &str, kind: Kind, d: Option<Act>| {
        let row = Row {
            label: label.to_string(),
            sub: sub.to_string(),
            kind,
        };
        out.push((row, d.map_or(Do::None, Do::Kept)));
    };
    let all = presets();
    let at = current(&all);
    if all.is_empty() {
        put(
            text("No presets yet"),
            text("A preset keeps your sound settings under one name"),
            Kind::Hero(Glyph::Sound),
            None,
        );
    } else {
        let names = names(&all);
        let mut tiles: Vec<cinder_ui::set5::Tile> = (0..all.len())
            .map(|i| {
                (
                    None,
                    shown_name(&names, i),
                    crate::sound::describe(&all[i].0),
                )
            })
            .collect();
        if at.is_none() {
            tiles.push((None, text("As it is now").into(), text("Not saved").into()));
        }
        let on = at.unwrap_or(tiles.len() - 1);
        put("", "", Kind::Tiles(tiles, Some(on)), Some(Act::Load));
    }
    match at {
        Some(_) => {}
        None if all.len() >= MAX => {
            let full = ui_format!("All {} are in use: delete one first", MAX);
            put(&full, "", Kind::Note, None);
        }
        None => put(
            text("Save this sound"),
            "",
            Kind::Button(Chip::On),
            Some(Act::Save),
        ),
    }
    let playing = PLAYING.lock().unwrap().clone().unwrap_or_default();
    let brings = number(&playing.album).is_some();
    if !playing.album.is_empty() && (at.is_some() || brings) {
        put(
            text("Remember for this album"),
            &playing.title,
            Kind::Toggle(brings),
            Some(Act::Album),
        );
    }
    let own = number(&playing.song).is_some();
    if !playing.song.is_empty() && (at.is_some() || own) {
        // The key is "\u{1e}title\u{1f}artist\u{1f}album": its first field names the song.
        let title = playing
            .song
            .trim_start_matches('\u{1e}')
            .split('\u{1f}')
            .next();
        put(
            text("Remember for this song"),
            title.unwrap_or_default(),
            Kind::Toggle(own),
            Some(Act::Song),
        );
    }
    put(
        text("Compare"),
        text("Two sounds: change one, then switch while you listen"),
        Kind::Pick(vec![letter(0).into(), letter(1).into()], side()),
        Some(Act::Side),
    );
    let (a, b) = (letter(side()), letter(1 - side()));
    let sub = match (SoundSetup {
        eq_preset: 0,
        ..other()
    }) == (SoundSetup {
        eq_preset: 0,
        ..now()
    }) {
        true => text("They are the same now").to_string(),
        false => ui_format!(
            "{other} starts as {}, to change one thing and compare",
            a,
            other = b
        ),
    };
    let copy = ui_format!("Copy {} to {other}", a, other = b);
    put(&copy, &sub, Kind::Act(false), Some(Act::Copy));
    put(
        text("Keep the jack’s settings too"),
        text("DAC EQ, mono and the linear amplifier"),
        Kind::Toggle(follow_bits() != 0),
        Some(Act::Jack),
    );
    if let Some(i) = at {
        let name = shown_name(&names(&all), i);
        put(text("Rename"), &name, Kind::Act(false), Some(Act::Rename));
        put(text("Delete"), &name, Kind::Act(false), Some(Act::Delete));
    }
    out
}

/// Carry a tap out. Saving and renaming come back with a name (`name_it`).
pub fn choose(d: Act, k: i32) -> (Vec<Save>, i32) {
    let all = presets();
    let live = now();
    match d {
        Act::Save | Act::Rename => (vec![], 0),
        Act::Load => {
            let i = k.max(0) as usize;
            if i >= all.len() || current(&all) == Some(i) {
                return (vec![], 0);
            }
            let mut out = Vec::new();
            let mut g = PLAYING.lock().unwrap();
            if let Some(p) = g.as_mut() {
                p.before.get_or_insert(live);
                // An album that brings a preset brings this one from now on.
                let mut of = albums();
                if let Some(e) = of.iter_mut().find(|(k, _)| *k == p.album) {
                    e.1 = i + 1;
                    out.extend(keep_albums(&of));
                }
            }
            drop(g);
            out.extend(load(&all, i));
            (out, ACT_SOUND)
        }
        Act::Delete => {
            let Some(i) = current(&all) else {
                return (vec![], 0);
            };
            let mut all = all;
            all.remove(i);
            LAST.store(usize::MAX, SeqCst);
            let mut of = albums();
            of.retain(|a| a.1 != i + 1);
            for a in &mut of {
                a.1 -= usize::from(a.1 > i + 1);
            }
            let mut out: Vec<Save> = keep(&all).into_iter().collect();
            out.extend(keep_albums(&of));
            (out, 0)
        }
        Act::Album => {
            let mut g = PLAYING.lock().unwrap();
            let Some(p) = g.as_mut().filter(|p| !p.album.is_empty()) else {
                return (vec![], 0);
            };
            let mut of = albums();
            let had = of.len();
            of.retain(|a| a.0 != p.album);
            let mut out = Vec::new();
            if of.len() < had {
                out.extend(keep_albums(&of));
                out.extend(put_back());
                return (out, ACT_SOUND);
            }
            let Some(i) = current(&all) else {
                return (vec![], 0);
            };
            out.extend(keep_before(&p.before.take().unwrap_or(live)));
            of.push((p.album.clone(), i + 1));
            out.extend(keep_albums(&of));
            (out, 0)
        }
        Act::Song => {
            let mut g = PLAYING.lock().unwrap();
            let Some(p) = g.as_mut().filter(|p| !p.song.is_empty()) else {
                return (vec![], 0);
            };
            let mut of = albums();
            let had = of.len();
            of.retain(|a| a.0 != p.song);
            let mut out = Vec::new();
            if of.len() < had {
                out.extend(keep_albums(&of));
                // Off: the album's own preset, if it has one, or the sound from before.
                let album = of.iter().find(|a| a.0 == p.album).map(|a| a.1);
                match album.filter(|n| (1..=all.len()).contains(n)) {
                    Some(n) => out.extend(load(&all, n - 1)),
                    None => out.extend(put_back()),
                }
                return (out, ACT_SOUND);
            }
            let Some(i) = current(&all) else {
                return (vec![], 0);
            };
            out.extend(keep_before(&p.before.take().unwrap_or(live)));
            of.push((p.song.clone(), i + 1));
            out.extend(keep_albums(&of));
            (out, 0)
        }
        Act::Side => {
            let to = k.clamp(0, 1) as usize;
            if to == side() {
                return (vec![], 0);
            }
            let mut new = play(&other());
            new.extend(lines(&live.body("bank_")));
            new.push(("setup".into(), to.to_string()));
            let mut out = crate::sound_pages::pin_jack_eq();
            out.extend(settings::put(new, vec![]));
            (out, ACT_SOUND)
        }
        Act::Copy => {
            let save = settings::put(lines(&live.body("bank_")), vec![]);
            (save.into_iter().collect(), 0)
        }
        // Both sides start from what plays, so turning it on changes nothing that is heard.
        Act::Jack => {
            let mut new = Vec::new();
            let on = follow_bits() == 0;
            if on {
                new = lines(&other().body("bank_"));
            }
            let bits = if on { FOLLOW_ALL } else { 0 };
            new.push(("profile_follow".into(), bits.to_string()));
            (settings::put(new, vec![]).into_iter().collect(), 0)
        }
    }
}

/// What the keyboard starts from: a new preset's number, or the name it has.
pub fn naming(new: bool) -> String {
    let all = presets();
    let i = if new {
        all.len()
    } else {
        current(&all).unwrap_or(0)
    };
    shown_name(&names(&all), i)
}

/// Done on the keyboard: keep the sound that plays under this name, or rename its preset. "Preset
/// 3" left as it was is kept as no name, so it follows its number.
pub fn name_it(new: bool, typed: &str) -> Vec<Save> {
    let mut all = presets();
    let i = if new {
        all.len()
    } else {
        current(&all).unwrap_or(usize::MAX)
    };
    let name = Some(clean_name(typed)).filter(|n| *n != shown_name(&[], i));
    let name = name.unwrap_or_default();
    if new && all.len() < MAX {
        all.push((now(), name));
        LAST.store(i, SeqCst);
    } else if let (false, Some(p)) = (new, all.get_mut(i)) {
        p.1 = name;
    } else {
        return vec![];
    }
    keep(&all).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn eq() -> i8 {
        crate::sound::bands::<10>("eq")[0]
    }

    /// Read the file again from the drive, as the next start does.
    struct File(std::path::PathBuf);
    impl File {
        fn new(name: &str, body: &str) -> File {
            let dir = std::env::temp_dir().join(format!("app5-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("cinder_settings.conf"), body).unwrap();
            let f = File(dir);
            f.start();
            f
        }
        fn start(&self) {
            LAST.store(usize::MAX, SeqCst);
            *PLAYING.lock().unwrap() = None;
            take_moved();
            let path = self.0.join("cinder_settings.conf");
            let path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            unsafe { settings::cinder_settings_load(path.as_ptr()) };
        }
        fn body(&self) -> String {
            std::fs::read_to_string(self.0.join("cinder_settings.conf")).unwrap()
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wrote(saves: Vec<Save>) {
        assert!(!saves.is_empty());
        saves.iter().for_each(Save::write);
    }

    fn tap(d: Act, k: i32) -> i32 {
        let (saves, act) = choose(d, k);
        saves.iter().for_each(Save::write);
        act
    }

    const V4: &str =
        "brightness=4\neq=8,0,0,0,0,0,0,0,0,0\nsound=1\nadv=33\njack_eq=10band\nsetup=1\n\
        bank_eq=2,0,0,0,0,0,0,0,0,0\nbank_sound=0\nbank_balance=50\nbank_adv=0\n\
        preset1_eq=4,0,0,0,0,0,0,0,0,0\npreset1_sound=2\npreset1_balance=40\npreset1_mono=1\n\
        preset1_name=Train\npreset2_eq=6,0,0,0,0,0,0,0,0,0\npreset2_sound=0\npreset2_balance=50\n\
        album_sound=1\tOne\u{1f}Ann\nalbum_sound=2\t\u{1e}Song\u{1f}Bob\u{1f}Two\n";

    /// v0.4's file: its presets load, save, take a name and go, and every line v0.4 reads is right
    /// after a start.
    #[test]
    fn v4_presets_load_save_and_go() {
        let _turn = settings::fresh();
        let f = File::new("presets", V4);
        assert_eq!(names(&presets()), ["Train", ""]);
        assert_eq!((current(&presets()), word().as_str()), (None, ""));
        // Loading one: what is not saved with a sound stays (mono, the amplifier).
        assert_eq!(tap(Act::Load, 0), ACT_SOUND);
        assert_eq!((eq(), word().as_str()), (4, "Train"));
        assert_eq!(settings::num("balance100", 0), 40);
        assert_eq!(settings::num("adv", 0), 32, "the amplifier stays on");
        assert!(!settings::flag("mono", false));
        assert_eq!(tap(Act::Load, 0), 0, "it plays already");
        // Another sound, saved under a name; left as "Preset 3" it has none.
        settings::keep("eq", "10,0,0,0,0,0,0,0,0,0");
        assert_eq!(word(), "");
        assert_eq!(naming(true), "Preset 3");
        wrote(name_it(true, "Preset 3"));
        assert_eq!(word(), "Preset 3");
        wrote(name_it(false, " Late\nnight "));
        f.start();
        assert_eq!(names(&presets()), ["Train", "", "Latenight"]);
        assert_eq!(presets()[2].0.eq_bands[0], 10);
        // The first goes: the rest move up, and so do the albums that name them.
        tap(Act::Load, 0);
        assert_eq!(tap(Act::Delete, 0), 0);
        f.start();
        assert_eq!(names(&presets()), ["", "Latenight"]);
        assert_eq!(albums(), [("\u{1e}Song\u{1f}Bob\u{1f}Two".to_string(), 1)]);
        let body = f.body();
        assert!(body.starts_with("brightness=4\n"), "{body}");
        assert!(!body.contains("preset3_"));
        assert_eq!(eq(), 4, "what plays does not change");
    }

    /// A and B each keep their own sound through a switch and a start; a copy makes them one.
    #[test]
    fn a_and_b_are_kept_apart() {
        let _turn = settings::fresh();
        let f = File::new("compare", V4);
        assert_eq!((side(), eq()), (1, 8));
        assert_eq!(tap(Act::Side, 1), 0, "B plays already");
        assert_eq!(tap(Act::Side, 0), ACT_SOUND);
        f.start();
        assert_eq!((side(), eq(), other().eq_bands[0]), (0, 2, 8));
        assert_eq!(
            settings::num("adv", 0),
            33 & !1 | 32,
            "A has no Source Direct"
        );
        assert_eq!(tap(Act::Copy, 0), 0);
        assert_eq!(other(), SoundSetup { ..now() });
        // Mono is one value for both, until the jack's settings are kept with a sound.
        settings::keep("mono", "1");
        tap(Act::Side, 1);
        assert!(settings::flag("mono", false));
        tap(Act::Jack, 0);
        settings::keep("mono", "0");
        tap(Act::Side, 0);
        assert!(settings::flag("mono", false), "A kept its own");
        tap(Act::Side, 1);
        assert!(!settings::flag("mono", true));
        assert_eq!(settings::num("profile_follow", 0), 7);
    }

    fn playing(title: &str, artist: &str, art: &str) -> Snapshot {
        let mut lib = cinder_ui::Library::sample();
        let row = &mut lib.songs[0];
        (row.title, row.artist, row.art) = (title.into(), artist.into(), art.into());
        row.album_artist.clear();
        let id = row.object_id;
        Snapshot {
            files: Arc::new(crate::backend::Files {
                song: [(id, 0)].into_iter().collect(),
                ..Default::default()
            }),
            library: Arc::new(lib),
            now_id: Some(id),
            lib: LoadState::Ready,
            ..Snapshot::default()
        }
    }

    /// An album brings its preset and the one after gives the sound back, also over a start in
    /// between; a song's own wins; tapping another preset moves the album to it.
    #[test]
    fn an_album_brings_its_sound_and_gives_it_back() {
        let _turn = settings::fresh();
        let f = File::new("album", V4);
        let go = |t: &str, a: &str, art: &str| {
            let (saves, words) = follow(&playing(t, a, art));
            saves.iter().for_each(Save::write);
            (take_moved(), words.unwrap_or_default())
        };
        assert_eq!(go("x", "Ann", "One"), (true, "Train for this album".into()));
        assert_eq!(eq(), 4);
        assert_eq!(go("y", "Ann", "One"), (false, String::new()), "same album");
        f.start();
        go("z", "Ann", "One");
        assert_eq!(go("Song", "Bob", "Two").1, "Preset 2 for this song");
        assert_eq!(eq(), 6);
        assert_eq!(go("Other", "Bob", "Two"), (true, String::new()));
        assert_eq!(eq(), 8, "the sound from before");
        assert!(!f.body().contains(BEFORE));
        // This album from now on: the sound to come back to is the one before the tap.
        tap(Act::Load, 1);
        tap(Act::Load, 0);
        assert_eq!(tap(Act::Album, 0), 0);
        assert_eq!(number("Two\u{1f}Bob"), Some(1));
        tap(Act::Load, 1);
        assert_eq!(number("Two\u{1f}Bob"), Some(2));
        f.start();
        assert_eq!(albums().len(), 3, "three lines of one key");
        go("Other", "Bob", "Two");
        assert_eq!(tap(Act::Album, 0), ACT_SOUND);
        assert_eq!((eq(), number("Two\u{1f}Bob")), (8, None));
    }

    /// Remember for this song: on keeps the preset for that song alone (v0.4's line, ahead of the
    /// album's); off gives back the album's preset where it has one, else the sound from before.
    #[test]
    fn a_song_keeps_its_own_sound() {
        let _turn = settings::fresh();
        let f = File::new("song", V4);
        let go = |t: &str, a: &str, art: &str| {
            let (saves, words) = follow(&playing(t, a, art));
            saves.iter().for_each(Save::write);
            words.unwrap_or_default()
        };
        let key = "\u{1e}Lone\u{1f}Cat\u{1f}Three";
        go("Lone", "Cat", "Three");
        assert!(
            rows().iter().all(|(_, d)| *d != Do::Kept(Act::Song)),
            "no preset on: no row"
        );
        tap(Act::Load, 1);
        assert!(rows().iter().any(|(_, d)| *d == Do::Kept(Act::Song)));
        assert_eq!(tap(Act::Song, 0), 0);
        assert_eq!(number(key), Some(2));
        f.start();
        go("Away", "Cat", "Three");
        assert_eq!(go("Lone", "Cat", "Three"), "Preset 2 for this song");
        assert_eq!(tap(Act::Song, 0), ACT_SOUND, "off");
        assert_eq!(number(key), None);
    }
}
