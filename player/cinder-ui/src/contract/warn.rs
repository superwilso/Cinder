//! What a theme's numbers may do, at two levels (owner 12-15: "almost anything anywhere"):
//! REFUSED, and the theme does not load (a part off the panel, a size the code cannot draw, no way
//! out of the theme), or a WARNING, and it loads and says what is unusual. Every finding is a
//! [`Mark`]: its level, the line to change, the part and the size it belongs to.

use crate::canvas::W;
use crate::np5;
use crate::sizes::Sizes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Refused,
    Warning,
}

impl Level {
    /// As the verdict's JSON says it.
    pub fn word(self) -> &'static str {
        match self {
            Level::Refused => "refused",
            Level::Warning => "warning",
        }
    }
}

/// One problem or warning. `key` is the `theme.conf` key to change, `slot` the part it belongs to
/// (a `parts()` slot, or empty), `size` `big`, `crop` or `huge` (or empty), `text` what is wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub level: Level,
    pub key: String,
    pub slot: String,
    pub size: String,
    pub text: String,
}

/// Everything the contract found, in the order it found it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub marks: Vec<Mark>,
}

impl Report {
    fn add(&mut self, level: Level, key: &str, slot: &str, size: &str, text: String) {
        let (key, slot, size) = (key.into(), slot.into(), size.into());
        self.marks.push(Mark {
            level,
            key,
            slot,
            size,
            text,
        });
    }

    pub(super) fn refuse(&mut self, key: &str, slot: &str, size: &str, why: String) {
        self.add(Level::Refused, key, slot, size, why);
    }

    pub(super) fn warn(&mut self, key: &str, slot: &str, size: &str, why: String) {
        self.add(Level::Warning, key, slot, size, why);
    }

    /// Why the theme is refused, one line each: "`key`: what is wrong".
    pub fn problems(&self) -> Vec<String> {
        self.marks
            .iter()
            .filter(|m| m.level == Level::Refused)
            .map(|m| format!("`{}`: {}", m.key, m.text))
            .collect()
    }

    /// What is unusual, one line each, with the size it is at.
    pub fn warnings(&self) -> Vec<String> {
        self.marks
            .iter()
            .filter(|m| m.level == Level::Warning)
            .map(|m| match m.size.as_str() {
                "" => m.text.clone(),
                size => format!("{} ({size})", m.text),
            })
            .collect()
    }
}

/// Now Playing's slot that moves the size-table field `field` (what `np5::parts` names its boxes).
pub(super) fn slot_of(field: &str) -> &str {
    match field {
        "cover_h" | "cover_top" => "page",
        "title_top" | "title_px" | "title_lh" | "artist_px" => "title",
        "heart" | "heart_icon" => "like",
        "rail_top" | "rail_bot" | "rail_h" | "thumb" => "rail",
        "times_base" | "times_px" => "times",
        "row_top" | "row_h" | "side_w" | "side_icon" | "skip_w" | "skip_icon" | "play_w"
        | "play_icon" => "transport",
        "bar_top" | "bar_icon" => "toolbar",
        other => other,
    }
}

/// A part's name in a sentence.
pub(super) fn plain(slot: &str) -> &str {
    match slot {
        "page" => "the cover",
        "title" => "the title",
        "like" => "the heart",
        "back" => "the back arrow",
        "rail" => "the seek bar",
        "times" => "the times",
        "transport" => "Play and skip",
        "toolbar" => "the bottom buttons",
        "codec" => "the file kind",
        "clock" => "the clock",
        "facts" => "the facts",
        "elapsed" => "the time played",
        "extras" => "shuffle, like and repeat",
        other => other,
    }
}

/// A part a theme deleted is said once, as a warning: the player works, but something is missing.
pub(super) fn deleted(r: &mut Report, size: &str, sl: &np5::Slots) {
    let key = |slot: &str| format!("layout.{size}.{slot}");
    let mut said = |slot: &str, why: &str| r.warn(&key(slot), slot, size, why.to_string());
    if sl.gone(np5::none::TRANSPORT) {
        said(
            "transport",
            "the transport is deleted: the side keys still play, pause and skip",
        );
    } else {
        for (b, slot, what) in [
            (
                np5::none::PLAY,
                "transport.play",
                "the hardware play key still plays and pauses",
            ),
            (
                np5::none::PREV,
                "transport.prev",
                "the hardware key still goes back",
            ),
            (
                np5::none::NEXT,
                "transport.next",
                "the hardware key still skips",
            ),
            (
                np5::none::SHUFFLE,
                "transport.shuffle",
                "shuffle is in Settings",
            ),
            (
                np5::none::REPEAT,
                "transport.repeat",
                "repeat is in Settings",
            ),
        ] {
            if sl.gone(b) {
                said(slot, &format!("`{slot}` is deleted: {what}"));
            }
        }
    }
    if sl.gone(np5::none::LIKE) {
        said(
            "like",
            "the heart is deleted: a song cannot be liked from Now Playing",
        );
    }
    if sl.times == np5::slots::Times::Hidden {
        said(
            "times",
            "the times are deleted: the song's progress has no numbers",
        );
    }
    if sl.gone(np5::none::TITLE) {
        said(
            "title",
            "the title is deleted: the song's name is not shown",
        );
    }
}

/// Text that would be cut with "…" in its box, from the longest strings a song brings (an estimate
/// by letters: the real measure needs the fonts, which the contract does not load).
// ponytail: letters x average advance; measure with the font set if this ever guesses wrong.
pub(super) fn cut_text(r: &mut Report, size: &str, g: &np5::Geo, sl: &np5::Slots) {
    let key = |slot: &str| format!("layout.{size}.{slot}");
    if let Some((x, _, brackets)) = sl.codec {
        // 13-px mono letters are about 8 px each: `// NOW PLAYING [FLAC 24/96]` or `FLAC 24/96 HR`.
        let need = if brackets { 27 } else { 14 } * 8;
        let room = np5::CODEC_W.min(W as i32 - x);
        if room < need {
            let text = format!("the codec line gets {room} px and would end in …; {need} or more");
            r.warn(&key("codec"), "codec", size, text);
        }
    }
    if let Some((_, _, w, h)) = sl.facts {
        let px = ((h / 3) as f32 * 0.4).min(g.artist_px + 2.0);
        // A name of 20 letters, half the text's size each.
        let need = (20.0 * px * 0.5) as i32;
        if w < need {
            let text = format!("the facts block is {w} px wide, so long names end in …");
            r.warn(&key("facts"), "facts", size, text);
        }
    }
    if let Some((_, _, w, h)) = sl.clock {
        let px = (h as f32 * 0.52).min(w as f32 / 3.2).min(160.0);
        // `Wednesday 30 September`: 22 letters.
        let need = (22.0 * (px / 5.0).max(16.0) * 0.5) as i32;
        if w < need {
            let text = format!("the clock band is {w} px wide, so the date would end in …");
            r.warn(&key("clock"), "clock", size, text);
        }
    }
}

/// Parts in an order Cinder never stacks them: the cover, the title, the seek bar, the controls and
/// the toolbar, top to bottom. Said once per pair that is the wrong way round.
pub(super) fn order(r: &mut Report, size: &str, parts: &[(&str, (i32, i32, i32, i32))]) {
    let at = |f: &str| parts.iter().find(|p| p.0 == f).filter(|p| p.1 .2 > 0);
    let usual = [
        ("cover_h", "page"),
        ("title_top", "title"),
        ("rail_top", "rail"),
        ("row_top", "transport"),
        ("bar_top", "toolbar"),
    ];
    let facts = at("facts");
    let shown: Vec<(&str, i32)> = usual
        .iter()
        .filter_map(|&(f, slot)| match f {
            "title_top" => at(f).or(facts).map(|p| (slot, p.1 .1)),
            _ => at(f).map(|p| (slot, p.1 .1)),
        })
        .collect();
    for (i, (a, ay)) in shown.iter().enumerate() {
        for (b, by) in &shown[i + 1..] {
            // The title may sit beside the cover, at the same height or above its foot.
            if by < ay && !(*a == "page" && *b == "title") {
                let text = format!("{} is above {}: an unusual order", plain(b), plain(a));
                r.warn(&format!("layout.{size}.{b}"), b, size, text);
            }
        }
    }
}

/// The listener's ways out of a theme (v0.5, read from `cinder-app5`):
/// - the Now Playing toolbar's Places or Settings button (the default toolbar has Places; a theme
///   may suggest its own), always;
/// - the pull-down panel (`quick_settings`, on by default) holds Brightness, Night, Sleep,
///   Bluetooth and Wi-Fi: no way to Places or Settings;
/// - a swipe down to Places, the top bar's ☰ and a Settings pin on the Shelf, each a setting the
///   listener turns on (all off at first);
/// - holding Power offers "Use Cinder's theme", for the one holding it down; it is not a route to
///   Places or Settings and is not counted.
///
/// So the one route a theme can take away is the toolbar's, and without it a fresh install has
/// no road to Places or Settings: refused.
pub(super) fn way_out(r: &mut Report, s: &Sizes) {
    let tools = np5::tools_of(s).unwrap_or_else(|| np5::Tool::DEFAULT.to_vec());
    let door = tools
        .iter()
        .any(|t| matches!(t, np5::Tool::Places | np5::Tool::Settings));
    use crate::scene::Do;
    for (i, size) in ["big", "crop", "huge"].iter().enumerate() {
        // The toolbar is drawn last, so nothing covers its buttons: they are there or deleted.
        // A button of the theme's own leads out too.
        let own = [Do::Places, Do::Settings, Do::Library];
        if own.iter().any(|&a| s.scene[i].does(a)) {
            continue;
        }
        let why = if s.turned {
            "the turned page has no toolbar and no button that leads out"
        } else if s.np_slots[i].gone(np5::none::TOOLBAR) {
            "the toolbar is deleted"
        } else if !door {
            "the toolbar has neither Places nor Settings"
        } else {
            continue;
        };
        // A warning, not a refusal (owner 12-15, "almost anything"): Hold Power ▸ "Use Cinder's
        // theme" always leads out, whatever the theme draws.
        let text = format!(
            "{why}: nothing on Now Playing leads to Places or Settings; \
             only Hold Power ▸ Use Cinder's theme leads out of it"
        );
        r.warn(&format!("layout.{size}.toolbar"), "toolbar", size, text);
    }
}

/// The editor's verdict (FORMAT v2): `{"name", "problems", "warnings", "marks"}`.
pub fn verdict_json(
    name: &str,
    problems: &[String],
    warnings: &[String],
    marks: &[Mark],
) -> String {
    use crate::json::json_str;
    let list = |v: &[String]| {
        format!(
            "[{}]",
            v.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(",")
        )
    };
    let marks: Vec<String> = marks
        .iter()
        .map(|m| {
            format!(
                "{{\"level\":{},\"key\":{},\"slot\":{},\"size\":{},\"text\":{}}}",
                json_str(m.level.word()),
                json_str(&m.key),
                json_str(&m.slot),
                json_str(&m.size),
                json_str(&m.text)
            )
        })
        .collect();
    format!(
        "{{\"name\":{},\"problems\":{},\"warnings\":{},\"marks\":[{}]}}",
        json_str(name),
        list(problems),
        list(warnings),
        marks.join(",")
    )
}

/// Cinder's own line for the part at `key` (`layout.big.title`): what its layout uses at that
/// size, or the keys list's example for a part Cinder does not place (the codec line, the clock).
/// A style key (`chip`) has its key's own default.
fn default_line(key: &str) -> String {
    let huge = key.contains(".huge.");
    let lock = key.contains(".lock.");
    let own = Sizes::default().parts(lock, huge);
    let cinder = crate::look::DataLook::default();
    let line = own
        .into_iter()
        .chain(
            [1, 3]
                .into_iter()
                .flat_map(|screen| crate::spots5::parts(&cinder, screen, huge)),
        )
        .find(|(k, _)| k == key)
        .map(|(_, p)| p.value);
    line.filter(|v| v != "none").unwrap_or_else(|| {
        let at = |huge: bool| key.replacen(if huge { "huge" } else { "big" }, "big", 1);
        crate::keys::all()
            .into_iter()
            .find(|k| k.key == at(huge))
            .map(|k| match (k.help, k.default) {
                (Some(help), _) => help.to_string(),
                (_, crate::keys::Def::Text(t)) => t,
                _ => String::new(),
            })
            .unwrap_or_default()
    })
}

/// A box as the editor reads it: `null` for a part that is deleted or has nothing to show.
fn rect_json(r: crate::slots::Rect, shown: bool) -> String {
    match r {
        (x, y, w, h) if shown && w > 0 && h > 0 => format!("[{x},{y},{w},{h}]"),
        _ => "null".to_string(),
    }
}

fn field_json(f: &crate::slots::Field) -> String {
    use crate::json::json_str;
    use crate::slots::Field;
    let words = |v: &[&str]| {
        format!(
            "[{}]",
            v.iter().map(|w| json_str(w)).collect::<Vec<_>>().join(",")
        )
    };
    match f {
        Field::Choice {
            id,
            label,
            options,
            value,
            alone,
        } => {
            let alone = match alone.is_empty() {
                true => String::new(),
                false => format!(",\"alone\":{}", words(alone)),
            };
            format!(
                "{{\"id\":{},\"label\":{},\"kind\":\"choice\",\"options\":{},\"value\":{}{alone}}}",
                json_str(id),
                json_str(label),
                words(options),
                json_str(value)
            )
        }
        Field::Whole {
            id,
            label,
            lo,
            hi,
            value,
        } => format!(
            "{{\"id\":{},\"label\":{},\"kind\":\"whole\",\"lo\":{lo},\"hi\":{hi},\"value\":{value}}}",
            json_str(id),
            json_str(label)
        ),
        Field::List {
            id,
            label,
            options,
            lo,
            hi,
            value,
        } => format!(
            "{{\"id\":{},\"label\":{},\"kind\":\"list\",\"lo\":{lo},\"hi\":{hi},\"options\":{},\"value\":{}}}",
            json_str(id),
            json_str(label),
            words(options),
            words(value)
        ),
    }
}

/// The editor's list of parts: each with its slot, key and box (`null` for a deleted part, whose
/// value is `none`), the line that puts it there, `default`: the line Cinder's own layout uses,
/// which Add back writes, and `edit` (how the editor changes it). A part with repeats has `also`;
/// one edited in words has its `form` and `fields`.
pub fn parts_json(all: &[(String, crate::slots::Spot)]) -> String {
    use crate::json::json_str;
    let one = |(key, part): &(String, crate::slots::Spot)| {
        let rect = rect_json(part.rect, part.value != "none");
        let also: Vec<String> = part.also.iter().map(|r| rect_json(*r, true)).collect();
        let also = match also.is_empty() {
            true => String::new(),
            false => format!(",\"also\":[{}]", also.join(",")),
        };
        let fields: Vec<String> = part.fields.iter().map(field_json).collect();
        let form = match part.form.is_empty() {
            true => String::new(),
            false => format!(
                ",\"form\":{},\"fields\":[{}]",
                json_str(&part.form),
                fields.join(",")
            ),
        };
        format!(
            "{{\"slot\":{},\"key\":{},\"rect\":{rect},\"value\":{},\"default\":{},\"edit\":\"{}\"{also}{form}}}",
            json_str(part.slot),
            json_str(key),
            json_str(&part.value),
            json_str(&default_line(key)),
            part.edit.word()
        )
    };
    format!("[{}]", all.iter().map(one).collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod tests {
    use super::super::{check, report};
    use super::*;
    use crate::look::DataLook;

    fn sizes(lines: &[(&str, &str)]) -> Sizes {
        let mut s = Sizes::default();
        for (k, v) in lines {
            assert_eq!(s.set_layout(k, v), Ok(true), "{k} = {v}");
        }
        s
    }

    /// The theme as a `theme.conf`, so the whole load path is tried.
    fn theme(lines: &[(&str, &str)]) -> (DataLook, Vec<String>) {
        let body: String = lines
            .iter()
            .map(|(k, v)| format!("layout.{k} = {v}\n"))
            .collect();
        DataLook::parse_lenient("mine", &format!("format = 2\n{body}"))
    }

    #[test]
    fn a_deleted_control_is_a_warning_with_a_mark() {
        for (key, slot, want) in [
            ("big.transport.play", "transport.play", "hardware play key"),
            (
                "big.transport.prev",
                "transport.prev",
                "hardware key still goes back",
            ),
            (
                "big.transport.next",
                "transport.next",
                "hardware key still skips",
            ),
            ("big.transport.shuffle", "transport.shuffle", "shuffle"),
            ("big.transport.repeat", "transport.repeat", "repeat"),
            ("big.transport", "transport", "side keys"),
            ("big.like", "like", "cannot be liked"),
            ("big.times", "times", "times are deleted"),
            ("big.title", "title", "title is deleted"),
        ] {
            let (d, errs) = theme(&[(key, "none")]);
            assert_eq!(errs, Vec::<String>::new(), "{key}: loads");
            assert!(
                d.warnings
                    .iter()
                    .any(|w| w.contains(want) && w.ends_with("(big)")),
                "{key}: {:?}",
                d.warnings
            );
            let m = d
                .marks
                .iter()
                .find(|m| m.slot == slot)
                .unwrap_or_else(|| panic!("{key}: {:?}", d.marks));
            assert_eq!((m.level, m.size.as_str()), (Level::Warning, "big"));
            assert_eq!(m.key, format!("layout.{key}"));
        }
        // Play deleted, hardware key still there: loads, and no more than that is said.
        let r = report(&sizes(&[("big.transport.play", "none")]));
        assert!(r.problems().is_empty());
    }

    /// The way out: with no Places or Settings button, the theme still loads (Hold Power ▸ Use
    /// Cinder's theme always leads out), and the verdict says so once per size.
    #[test]
    fn a_now_playing_with_no_way_to_places_or_settings_is_a_warning() {
        let (d, errs) = theme(&[("big.toolbar", "none")]);
        assert_eq!(errs, Vec::<String>::new(), "loads");
        let said: Vec<_> = d
            .warnings
            .iter()
            .filter(|w| w.contains("toolbar"))
            .collect();
        assert_eq!(said.len(), 1, "{:?}", d.warnings);
        assert!(
            said[0].starts_with("the toolbar is deleted: nothing on Now Playing leads"),
            "{said:?}"
        );
        assert!(said[0].contains("Hold Power"), "{said:?}");
        let m = d.marks.iter().find(|m| m.slot == "toolbar").unwrap();
        assert_eq!(
            (m.level, m.key.as_str(), m.size.as_str()),
            (Level::Warning, "layout.big.toolbar", "big")
        );
        // Every size is its own.
        let w = report(&sizes(&[("huge.toolbar", "none")])).warnings();
        assert!(
            w.iter()
                .any(|w| w.contains("toolbar is deleted") && w.ends_with("(huge)")),
            "{w:?}"
        );
        // A suggested bar with no Places or Settings: loads, with the note.
        let s = sizes(&[("huge.toolbar", "library, upnext, sound")]);
        assert!(check(&s).is_empty());
        assert!(report(&s)
            .warnings()
            .iter()
            .any(|w| w.contains("neither Places nor Settings")));
        // A suggestion with either one says nothing.
        for bar in [
            "library, places",
            "sound, settings",
            "724 upnext, settings, lyrics",
        ] {
            let s = sizes(&[("huge.toolbar", bar)]);
            assert!(check(&s).is_empty(), "{bar}");
            assert!(
                !report(&s)
                    .warnings()
                    .iter()
                    .any(|w| w.contains("Places or Settings")),
                "{bar}"
            );
        }
    }

    #[test]
    fn a_part_over_another_or_in_an_odd_place_is_a_warning() {
        let s = sizes(&[("big.title", "24,620 w368")]);
        assert!(check(&s).is_empty(), "overlap loads");
        let w = report(&s).warnings();
        assert!(
            w.iter()
                .any(|w| w == "the title and Play and skip overlap (big)"),
            "{w:?}"
        );
        assert!(
            w.iter()
                .any(|w| w.contains("is above") && w.contains("unusual order")),
            "{w:?}"
        );
        // Text that would end in an ellipsis.
        let s = sizes(&[("big.codec", "400,500 brackets")]);
        assert!(check(&s).is_empty());
        let w = report(&s).warnings();
        assert!(
            w.iter()
                .any(|w| w.contains("codec line gets 80 px and would end in …")),
            "{w:?}"
        );
        // Under 56 px and the status bar are warnings.
        let mut s = Sizes::default();
        s.set("now_playing.big.top", "10").unwrap();
        s.set("now_playing.big.play_w", "50").unwrap();
        s.set("now_playing.big.title_lh", "20").unwrap();
        assert!(check(&s).is_empty());
        let w = report(&s).warnings().join("\n");
        for want in [
            "no room for the status bar",
            "50 px is too small to tap",
            "shorter than the title",
        ] {
            assert!(w.contains(want), "{want}: {w}");
        }
        // A deleted play button has no size to warn about.
        s.set_layout("big.transport.play", "none").unwrap();
        assert!(!report(&s).warnings().join("").contains("50 px"));
    }

    #[test]
    fn the_verdict_json_carries_warnings_and_marks() {
        let (d, errs) = theme(&[("big.transport.play", "none"), ("big.like", "300,640")]);
        let json = verdict_json(&d.name, &errs, &d.warnings, &d.marks);
        assert!(
            json.starts_with("{\"name\":\"mine\",\"problems\":[],\"warnings\":[\""),
            "{json}"
        );
        assert!(json.contains("{\"level\":\"warning\",\"key\":\"layout.big.transport.play\",\"slot\":\"transport.play\",\"size\":\"big\",\"text\":\""), "{json}");
        // A refused theme names its problem in both: a seek band of no height.
        let (d, errs) =
            DataLook::parse_lenient("mine", "format = 2\nsize.now_playing.big.bar_top = 800\n");
        let json = verdict_json(&d.name, &errs, &d.warnings, &d.marks);
        assert!(
            json.contains("\"problems\":[\"`size.now_playing.big."),
            "{json}"
        );
        assert!(
            json.contains("{\"level\":\"refused\",\"key\":\"size.now_playing.big."),
            "{json}"
        );
        // Deleted parts are listed with a null box.
        let s = sizes(&[("big.title", "none")]);
        let json = parts_json(&s.parts(false, false));
        assert!(json.contains("{\"slot\":\"title\",\"key\":\"layout.big.title\",\"rect\":null,\"value\":\"none\",\"default\":\"24,516 w"), "{json}");
        // A part Cinder does not place has the keys list's example for its default.
        assert!(json.contains("\"default\":\"24,500 brackets\""), "{json}");
        assert!(
            json.contains("\"slot\":\"page\",\"key\":\"layout.big.page\",\"rect\":[0,36,480,480]"),
            "{json}"
        );
    }

    #[test]
    fn keys_json_marks_the_layout_keys_that_take_none() {
        let keys = crate::keys::json();
        let line = |k: &str| {
            keys.lines()
                .find(|l| l.contains(&format!("\"key\":\"{k}\"")))
                .unwrap()
                .to_string()
        };
        for k in [
            "layout.big.title",
            "layout.crop.extras",
            "layout.huge.transport.play",
            "layout.big.lock.cover",
        ] {
            assert!(line(k).contains("\"none\":true"), "{k}");
        }
        for k in [
            "layout.big.lock.hint",
            "layout.big.places.tiles",
            "size.now_playing.big.heart",
        ] {
            assert!(!line(k).contains("\"none\""), "{k}");
        }
    }

    /// The player's verdicts.tsv: `ok`, then one `warning:` line each.
    #[test]
    fn verdicts_say_the_warnings_after_ok() {
        let body = "format = 2\nlayout.big.transport.play = none\n".to_string();
        let (ok, bad) = crate::look::load_folder(vec![("calm".into(), Ok(body))]);
        assert!(bad.is_empty());
        let v = crate::look::verdicts(&ok, &bad);
        let lines: Vec<&str> = v.lines().skip(1).collect();
        assert_eq!(lines[0], "calm\tok");
        assert!(
            lines[1].starts_with("calm\twarning: `transport.play` is deleted"),
            "{lines:?}"
        );
        assert!(lines[1].ends_with("(big)"));
    }
}
