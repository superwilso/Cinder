//! Look ▸ Theme ▸ Adjust (owner 12-03): Now Playing's seven switches. A theme sets its own
//! (`cinder_ui::look::NP_KEYS`); a listener's change is kept for that theme alone, in
//! `cinder_v5.conf` as `v5_adj.<theme>.<key>`. Opened from the Adjust row under the theme tiles,
//! or by tapping the chosen tile again.

use crate::settings;
use cinder_ui::i18n::text;
use cinder_ui::look::{self, DataLook, NP_KEYS};
use cinder_ui::set5::{Kind, Row};

/// One of `NP_KEYS`, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Cover,
    Count,
    Tint,
    Lyrics,
    /// On: the minimal volume readout.
    Hud,
    /// On: the big cover at night.
    NightCover,
    NightNext,
}

use Key::*;

impl Key {
    pub const ALL: [Key; 7] = [Cover, Count, Tint, Lyrics, Hud, NightCover, NightNext];

    /// Its row: label, the line under it, and the words of a two-way pick (None: a switch).
    pub(crate) fn row(self) -> (&'static str, &'static str, Option<[&'static str; 2]>) {
        match self {
            Cover => (
                "Cover",
                "Whole shows all of it. Crop fills the width and gives the controls more room",
                Some(["Whole", "Crop"]),
            ),
            Count => ("Track number", "“3 / 12” between the times", None),
            Tint => (
                "Cover tint",
                "The background takes the cover’s colour",
                None,
            ),
            Lyrics => ("Lyrics line", "The line being sung, over the cover", None),
            Hud => ("Volume readout", "", Some(["Full", "Minimal"])),
            NightCover => (
                "Big cover at night",
                "Off: small, with the song beside it",
                None,
            ),
            NightNext => ("Next songs at night", "Off: the middle stays dark", None),
        }
    }
}

fn stored(theme: &str, k: Key) -> String {
    format!("v5_adj.{theme}.{}", NP_KEYS[k as usize].0)
}

/// The listener's change to `k` for `theme`, if there is one.
fn changed(theme: &str, k: Key) -> Option<bool> {
    match settings::get(&stored(theme, k)).as_deref() {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

/// `k` for theme `t`: the listener's change, else the theme's own.
pub fn on_for(t: &DataLook, k: Key) -> bool {
    changed(&t.id, k).unwrap_or(t.np[k as usize])
}

/// `k` for the theme in force.
pub fn on(k: Key) -> bool {
    on_for(look::active(), k)
}

/// The Lyrics line for the song playing: Some (the line being sung, "" between lines) while the
/// switch is on and the song has synced lyrics, so Night's next songs stay put for the song.
pub fn sung(s: &crate::backend::Snapshot) -> Option<&str> {
    let l = s
        .lyrics
        .as_deref()
        .filter(|l| on(Lyrics) && l.is_synced())?;
    Some(
        l.current(s.now_ms())
            .map_or("", |i| l.lines[i].text.as_str()),
    )
}

/// Set `k` for `t`. The theme's own value is kept as no change, so the theme's maker can change it.
fn set(t: &DataLook, k: Key, v: bool) -> Option<settings::Save> {
    let word = match v {
        _ if v == t.np[k as usize] => "",
        true => "1",
        false => "0",
    };
    settings::set(&stored(&t.id, k), word)
}

/// What the page holds for `t`, and what each row does (`Some(k)`: switch `k`; None: a note, a
/// heading, or Back to the theme's own as the last row when anything was changed).
pub fn rows(t: &DataLook) -> Vec<(Row, Option<Key>)> {
    let row = |label: &str, sub: String, kind| Row {
        label: text(label).to_string(),
        sub,
        kind,
    };
    let mut out = vec![(
        row(
            &cinder_ui::ui_format!(
                "{name}: what you change here is kept for this theme",
                name = t.name
            ),
            String::new(),
            Kind::Note,
        ),
        None,
    )];
    // A theme whose cover is already small has no Cover or night choices (owner 12-03).
    let own = cinder_ui::np5::small_cover(&t.sizes);
    for k in Key::ALL {
        if k == Cover {
            out.push((row("NOW PLAYING", String::new(), Kind::Sec), None));
        }
        if own && matches!(k, Cover | NightCover | NightNext) {
            continue;
        }
        // A switch that does nothing is not shown: the Lyrics line lies over the cover, and a skin
        // or a tape has none; Cover tint colours the page, which their pictures can hide.
        if (k == Lyrics && cinder_ui::np5::no_page(&t.sizes))
            || (k == Tint && cinder_ui::np5::no_tint(t))
        {
            continue;
        }
        match k {
            NightCover => out.push((row("AT NIGHT", String::new(), Kind::Sec), None)),
            // Only the small cover leaves room for them.
            NightNext if on_for(t, NightCover) => continue,
            _ => {}
        }
        let (label, sub, words) = k.row();
        let v = on_for(t, k);
        let kind = match words {
            Some(w) => Kind::Pick(w.map(|w| text(w).to_string()).into(), usize::from(v)),
            None => Kind::Toggle(v),
        };
        let own = t.np[k as usize];
        let sub = if changed(&t.id, k).is_some_and(|c| c != own) {
            let word = match words {
                Some(w) => w[usize::from(own)],
                None if own => "on",
                None => "off",
            };
            cinder_ui::ui_format!("{name}’s own: {word}", name = t.name, word = text(word))
        } else {
            text(sub).to_string()
        };
        out.push((row(label, sub, kind), Some(k)));
    }
    if Key::ALL.iter().any(|&k| changed(&t.id, k).is_some()) {
        let label = cinder_ui::ui_format!("Back to {name}’s own", name = t.name);
        let back = Row {
            label,
            sub: text("Clears what you changed here").to_string(),
            kind: Kind::Act(false),
        };
        out.push((back, None));
    }
    out
}

/// Row `k` of a switch was tapped (a pick: option `k`; a switch: it flips). None: Back to the
/// theme's own.
pub fn choose(t: &DataLook, key: Option<Key>, k: usize) -> Vec<settings::Save> {
    match key {
        Some(key @ (Cover | Hud)) => set(t, key, k == 1).into_iter().collect(),
        Some(key) => set(t, key, !on_for(t, key)).into_iter().collect(),
        None => Key::ALL
            .iter()
            .filter(|&&k| changed(&t.id, k).is_some())
            .filter_map(|&k| settings::set(&stored(&t.id, k), ""))
            .collect(),
    }
}

/// Once, the first time v0.5 finds its theme: the Now Playing switches set before Adjust (v0.4's,
/// and v0.5's Look rows) become changes to that theme where they differ from its own. v0.4's
/// keys stay as they are, for a rollback. Not `volume_hud`: v0.4 writes `full` into every file,
/// chosen or not, so it would undo Cinder's own Minimal (owner 12-03).
pub fn carry(t: &DataLook) -> Vec<settings::Save> {
    if settings::get("v5_adj_carried").is_some() {
        return Vec::new();
    }
    let old = [
        ("v5_cover", Cover, "crop"),
        ("np_count", Count, "1"),
        ("np_tint", Tint, "1"),
        ("np_lyrics", Lyrics, "1"),
        ("np_night_cover", NightCover, "1"),
        ("np_night_next", NightNext, "1"),
    ];
    let mut saves: Vec<settings::Save> = old
        .iter()
        .filter_map(|&(key, k, yes)| {
            let v = settings::get(key).filter(|v| !v.is_empty())? == yes;
            (v != t.np[k as usize] && changed(&t.id, k).is_none()).then(|| set(t, k, v))?
        })
        .collect();
    if !saves.is_empty() {
        eprintln!(
            "cinder-app5: {} Now Playing switch(es) carried to {}",
            saves.len(),
            t.id
        );
    }
    saves.extend(settings::set("v5_adj_carried", "1"));
    saves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big_art() -> DataLook {
        look::builtins()
            .into_iter()
            .find(|t| t.id == "big-art")
            .unwrap()
    }

    /// v0.4's Track number comes up as Cinder's, once; its always-written readout does not.
    #[test]
    fn v04_switches_carry_over_once() {
        let _turn = settings::fresh();
        for (k, v) in [("np_count", "1"), ("np_tint", "0"), ("volume_hud", "full")] {
            let _ = settings::set(k, v);
        }
        let c = DataLook::default();
        carry(&c);
        assert!(on_for(&c, Count), "Track number carried");
        assert!(!on_for(&c, Tint));
        assert!(on_for(&c, Hud), "Cinder's own Minimal stays");
        assert_eq!(
            changed("cinder", Tint),
            None,
            "the same as Cinder's own: no change kept"
        );
        let _ = settings::set(&stored("cinder", Count), "");
        carry(&c);
        assert!(!on_for(&c, Count), "only once");
    }

    /// A change is kept for its theme alone, shows the theme's own, and Back clears it.
    #[test]
    fn changes_are_per_theme() {
        let _turn = settings::fresh();
        let (c, b) = (DataLook::default(), big_art());
        assert!(
            on_for(&b, Cover) && on_for(&b, Tint) && !on_for(&b, Hud),
            "Big Art's own"
        );
        choose(&c, Some(Cover), 1);
        assert!(on_for(&c, Cover) && on_for(&b, Cover));
        choose(&b, Some(Cover), 0);
        assert!(on_for(&c, Cover) && !on_for(&b, Cover));
        let r = rows(&c);
        let cover = r.iter().find(|(_, k)| *k == Some(Cover)).unwrap();
        assert_eq!(cover.0.sub, "Cinder’s own: Whole");
        assert_eq!(r.last().unwrap().0.label, "Back to Cinder’s own");
        choose(&c, None, 0);
        assert!(
            !on_for(&c, Cover) && !on_for(&b, Cover),
            "Cinder's back, Big Art's kept"
        );
        // Choosing the theme's own value again is no change.
        choose(&b, Some(Cover), 1);
        assert_eq!(changed("big-art", Cover), None);
    }

    /// The Lyrics line: only with the switch on and synced lyrics; "" before the first line.
    #[test]
    fn the_lyrics_line_needs_the_switch_and_synced_words() {
        use cinder_ui::lyrics::{Line, Lyrics as Words};
        let _turn = settings::fresh();
        let line = |at_ms, text: &str| Line {
            at_ms,
            text: text.into(),
        };
        let mut s = crate::backend::Snapshot {
            lyrics: Some(std::sync::Arc::new(Words {
                lines: vec![line(Some(1_000), "First"), line(Some(5_000), "Second")],
            })),
            pos_ms: 6_000,
            ..Default::default()
        };
        let c = DataLook::default();
        assert_eq!(sung(&s), None, "off");
        choose(&c, Some(Lyrics), 0);
        assert_eq!(sung(&s), Some("Second"));
        s.pos_ms = 0;
        assert_eq!(
            sung(&s),
            Some(""),
            "kept for the song: Night's rows stay put"
        );
        s.lyrics = Some(std::sync::Arc::new(Words {
            lines: vec![line(None, "Plain")],
        }));
        assert_eq!(sung(&s), None, "plain lyrics have no line being sung");
    }

    /// Next songs at night needs the small cover.
    #[test]
    fn next_songs_only_with_the_small_cover() {
        let _turn = settings::fresh();
        let c = DataLook::default();
        let has = |t: &DataLook| rows(t).iter().any(|(_, k)| *k == Some(NightNext));
        assert!(has(&c));
        choose(&c, Some(NightCover), 0);
        assert!(!has(&c));
    }

    /// A tape or a skin has no cover for the lyric line to lie over, so Adjust has no such row, and
    /// no Cover tint where its pictures hide the page (there, on and off drew the same).
    #[test]
    fn a_skin_or_a_tape_offers_only_what_shows() {
        let _turn = settings::fresh();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui/themes-bundle");
        let builtins = cinder_ui::palette::builtins();
        let decode = cinder_core::png_rgba::decode_png_rgba;
        let themes = cinder_ui::look::read_folder(std::path::Path::new(root), &builtins, decode).0;
        let has = |t: &DataLook, key| rows(t).iter().any(|(_, k)| *k == Some(key));
        let c = DataLook::default();
        assert!(has(&c, Lyrics) && has(&c, Tint));
        for (id, tint) in [
            ("cassette-clear", true),
            ("cassette-upright", true),
            ("cassette-deck", false),
            ("winamp-ember", false),
            ("winamp-pocket", false),
        ] {
            let t = themes.iter().find(|t| t.id == id).unwrap();
            assert_eq!((has(t, Lyrics), has(t, Tint)), (false, tint), "{id}");
        }
    }
}
