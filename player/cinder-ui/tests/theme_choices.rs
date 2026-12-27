//! A theme key that changes nothing on any preview screen is one the player forgot to draw, or one
//! the editor cannot show. Every choice's every option, and every size, must show somewhere.

use cinder_ui::keys::{self, Def, Key};
use cinder_ui::look::DataLook;
use cinder_ui::preview::{self, Shot, SCREENS};
use cinder_ui::text::FontSet;
use cinder_ui::theme::CINDER;

/// Big, Huge and the cropped cover by day, then by night, for the keys that are Night's own.
const VIEWS: [(bool, bool, bool); 6] = [
    (false, false, false),
    (true, false, false),
    (false, true, false),
    (false, false, true),
    (true, false, true),
    (false, true, true),
];

/// Drawn on the player but not in a preview: how it starts, and what needs another state.
const ELSEWHERE: [&str; 6] = [
    "density",          // which size the player starts at
    "np.cover",         // which cover it starts with: the preview shows both
    "art.from",         // where a skin or a tape comes from: none is loaded here
    "library.headings", // on Albums: the preview's list is Songs
    // How far a short page's rows grow to fill it: `page5_tests` holds it.
    "size.library.big.row_max",
    "size.library.huge.row_max",
];

/// The line that has to stand beside a key for it to matter.
fn beside(key: &str) -> &'static str {
    match key {
        k if k.starts_with("type.toolbar") => "toolbar = labels\n",
        // Parts only the arranged Library has.
        "library.lists" => "library.layout = tabs\n",
        k if k.starts_with("size.library.")
            && ["switch_h", "tabs_h", "shuffle_h", "tools_h"]
                .iter()
                .any(|f| k.ends_with(f)) =>
        {
            "library.layout = tabs\n"
        }
        _ => "",
    }
}

fn shots() -> impl Iterator<Item = Shot> {
    VIEWS.into_iter().flat_map(|(huge, crop, night)| {
        // Only Now Playing (and what lies over it) has a cropped layout.
        let screens = if crop { 0..1 } else { 0..SCREENS.len() };
        screens.map(move |screen| Shot {
            screen,
            huge,
            crop,
            night,
            sample: 0,
        })
    })
}

/// The lines that try `k`: every other option, or a number well away from the default.
fn tries(k: &Key) -> Vec<String> {
    // Two words on one line.
    match k.kind {
        "line" => {
            return ["2 solid", "1 dashed"]
                .map(|v| format!("{} = {v}", k.key))
                .into()
        }
        "type" => {
            // The default's own weight, and 800: what the title's 700 is drawn at.
            let own = |w: &str| {
                matches!(&k.default, Def::Text(t) if t.ends_with(w))
                    || (k.key == "type.title" && w == "800")
            };
            let other = k.options.iter().filter(|w| !own(w));
            return other.map(|w| format!("{} = 24 / {w}", k.key)).collect();
        }
        _ => {}
    }
    let is = |v: &str| matches!(&k.default, Def::Text(t) if t == v);
    let other = k.options.iter().filter(|o| !is(o));
    let mut all: Vec<String> = other.map(|o| format!("{} = {o}", k.key)).collect();
    if let (Some(lo), Some(hi), Def::Num(n)) = (k.lo, k.hi, &k.default) {
        let step = ((hi - lo) / 6.0).max(1.0).round();
        let near = [n - step, n + step, n - 2.0, n + 2.0];
        let near = near.into_iter().filter(|v| (lo..=hi).contains(v));
        all.push(
            near.map(|v| format!("{} = {v}", k.key))
                .collect::<Vec<_>>()
                .join("|"),
        );
    }
    all
}

#[test]
fn every_choice_shows_somewhere() {
    let f = FontSet::load();
    let draw = |d: &DataLook, s| preview::draw(&f, d, &CINDER, s).buf;
    let besides = ["", beside("type.toolbar"), beside("library.lists")];
    let plains = besides.map(|b| {
        let d = DataLook::parse("test", &format!("format = 2\n{b}")).unwrap();
        shots().map(|s| draw(&d, s)).collect::<Vec<_>>()
    });
    let mut dead = Vec::new();
    for k in keys::all() {
        if ELSEWHERE.contains(&k.key.as_str()) {
            continue;
        }
        for line in tries(&k) {
            // Any of the numbers will do: some are refused beside Cinder's others, some draw alike.
            let looks: Vec<DataLook> = (line.split('|'))
                .filter_map(|l| {
                    DataLook::parse("test", &format!("format = 2\n{}{l}\n", beside(&k.key))).ok()
                })
                .collect();
            let at = besides.iter().position(|b| *b == beside(&k.key));
            let plain = &plains[at.unwrap()];
            let shows = |d: &DataLook| shots().zip(plain).any(|(s, b)| draw(d, s) != *b);
            if !looks.iter().any(shows) {
                dead.push(line);
            }
        }
    }
    assert!(
        dead.is_empty(),
        "{} change no screen:\n{}",
        dead.len(),
        dead.join("\n")
    );
}
