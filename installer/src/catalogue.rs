//! The component catalogue: what an install is allowed to leave out, and how the answer is
//! written down.
//!
//! `cinder-home/deploy/components.conf` is the single source of truth — it is embedded at build
//! time (see `build.rs`) rather than duplicated here, so the picker can never offer a component
//! the device-side `install_cinderhome.sh` does not understand, and vice versa.

/// What values a component accepts. `Bool` is a checkbox, `Enum` a one-of-N choice.
#[derive(Clone, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Enum(Vec<String>),
}

/// One value of an enum component as the person installing sees it: `label` is what the
/// drop-down shows, `help` the sentence that says what picking it does.
#[derive(Clone)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub help: String,
}

#[derive(Clone)]
pub struct Comp {
    pub id: String,
    pub var: String,
    pub kind: Kind,
    pub default: String,
    pub title: String,
    /// Paragraphs separated by a blank line; a bullet is a line of its own. Lines are NOT
    /// wrapped — each front end wraps to its own width.
    pub desc: String,
    /// One per enum value, in the catalogue's order. Empty for a bool.
    pub choices: Vec<Choice>,
    pub value: String,
    /// The `[Name]` above it in the catalogue: the installer page it is on.
    pub group: String,
    /// What it changes on the player and how to undo it (`! ` lines), for the review page.
    pub risk: String,
    /// The starting point that ticks it (`+ ` line): a [`Start`]'s word, or empty.
    pub start: String,
    /// Options this one does not work without (`& id` lines). [`apply_needs`] switches them on.
    pub needs: Vec<String>,
    /// Why the installer recommends it (`* ` lines): what else on the player needs it. Shown
    /// while it is off. Empty for most options.
    pub recommend: String,
}

/// Where a guided install begins, before any page is changed. `Cinder` is the defaults; `Basics`
/// takes the bools tagged `+ usual` off them, `Everything` adds the ones tagged `+ everything`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Cinder,
    Basics,
    Everything,
}

/// The tag of an option that is on unless the person says otherwise.
const USUAL: &str = "usual";

impl Start {
    pub const ALL: [Start; 3] = [Start::Cinder, Start::Basics, Start::Everything];
    pub fn label(self) -> &'static str {
        match self {
            Start::Cinder => "Cinder",
            Start::Basics => "Only the basics",
            Start::Everything => "Everything",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Start::Cinder => "The player with most of its options, as the author uses it. Untick any you do not want.",
            Start::Basics => "The player without the extras: no Wi-Fi, AAC, search, audiobooks or sound options.",
            Start::Everything => "Adds SBC XQ, which a few older headphones will not connect with.",
        }
    }
    /// What it sets a bool tagged `tag` to; `None` leaves the default.
    fn sets(self, tag: &str) -> Option<&'static str> {
        match (self, tag) {
            (Start::Basics, USUAL) => Some("0"),
            (Start::Everything, "everything") => Some("1"),
            _ => None,
        }
    }
}

/// Switch on every option an option that is on needs (`& id`), and what those need in turn.
/// Returns (option, what it switched on) for each one it had to switch on, so a front end can say
/// so: AAC over Bluetooth used to need "Mono and soundscapes" in a sentence nobody found (#Head-Fi
/// 11-06), and an install with AAC ticked and that one not quietly had no AAC.
pub fn apply_needs(comps: &mut [Comp]) -> Vec<(String, String)> {
    let mut turned = Vec::new();
    loop {
        let missing: Vec<(String, String)> = comps
            .iter()
            .filter(|c| c.is_on())
            .flat_map(|c| c.needs.iter().map(move |n| (c.title.clone(), n.clone())))
            .filter(|(_, n)| comps.iter().any(|d| &d.id == n && !d.is_on()))
            .collect();
        if missing.is_empty() {
            return turned;
        }
        for (who, n) in missing {
            if let Some(d) = comps.iter_mut().find(|d| d.id == n) {
                if !d.is_on() {
                    d.value = "1".into();
                    turned.push((who, d.title.clone()));
                }
            }
        }
    }
}

/// Set every component to `start`: defaults, then the bools it changes.
pub fn apply_start(comps: &mut [Comp], start: Start) {
    for c in comps {
        c.value = start.sets(&c.start).unwrap_or(&c.default).to_string();
    }
}

impl Comp {
    pub fn allowed(&self) -> Vec<String> {
        match &self.kind {
            Kind::Bool => vec!["0".into(), "1".into()],
            Kind::Enum(v) => v.clone(),
        }
    }

    pub fn valid(&self, v: &str) -> bool {
        self.allowed().iter().any(|a| a == v)
    }

    pub fn cycle(&mut self) {
        let a = self.allowed();
        let i = a.iter().position(|x| *x == self.value).unwrap_or(0);
        self.value = a[(i + 1) % a.len()].clone();
    }

    pub fn is_on(&self) -> bool {
        self.value != "0"
    }

    /// A value as the person installing reads it: "on"/"off" for a bool, the choice's label for
    /// an enum, with "(default)" after the catalogue's default.
    pub fn label_of(&self, v: &str) -> String {
        let base = match self.kind {
            Kind::Bool => if v == "0" { "off" } else { "on" }.to_string(),
            Kind::Enum(_) => self
                .choices
                .iter()
                .find(|c| c.value == v)
                .map_or_else(|| v.to_string(), |c| c.label.clone()),
        };
        if v == self.default && matches!(self.kind, Kind::Enum(_)) {
            format!("{base} (default)")
        } else {
            base
        }
    }

    /// One of the Language checkboxes (`CINDER_LANG_<TAG>`). The window shows them together, as
    /// one list, however many there are.
    pub fn is_language(&self) -> bool {
        self.var.starts_with("CINDER_LANG_")
    }

    /// The language as that list names it: the title without its "Language: ".
    pub fn language_name(&self) -> &str {
        self.title.strip_prefix("Language: ").unwrap_or(&self.title)
    }

    /// The language in its own name only, as language pickers show it: "简体中文", without the
    /// "(Simplified Chinese)" the confirmation and the description keep.
    pub fn language_native(&self) -> &str {
        let name = self.language_name();
        name.split_once(" (").map_or(name, |(native, _)| native)
    }

    /// The current value, as `label_of` puts it.
    pub fn shown(&self) -> String {
        self.label_of(&self.value)
    }

    /// The description laid out for reading: the first paragraph, then every choice with the
    /// current one marked `on` and the rest `off`, then the remaining paragraphs. The choices go
    /// after the first paragraph because that paragraph says what is being chosen.
    pub fn explain(&self, on: &str, off: &str) -> String {
        let (first, rest) = match self.desc.split_once("\n\n") {
            Some((a, b)) => (a, Some(b)),
            None => (self.desc.as_str(), None),
        };
        let mut s = first.to_string();
        if !self.choices.is_empty() {
            s.push_str("\n\n");
            for (n, c) in self.choices.iter().enumerate() {
                if n > 0 {
                    s.push('\n');
                }
                let mark = if c.value == self.value { on } else { off };
                s.push_str(&format!("{mark} {} — {}", self.label_of(&c.value), c.help));
            }
        }
        if let Some(r) = rest {
            s.push_str("\n\n");
            s.push_str(r);
        }
        s
    }
}

/// The ticked languages on one line, for the confirmation; English when none is, which is what
/// the player then shows.
pub fn languages_shown(comps: &[Comp]) -> String {
    let on: Vec<&str> = comps
        .iter()
        .filter(|c| c.is_language() && c.is_on())
        .map(Comp::language_name)
        .collect();
    if on.is_empty() {
        "English".into()
    } else {
        on.join(", ")
    }
}

/// Parse `deploy/components.conf`. Format: `id | VARNAME | type | default | title`, followed by
/// indented lines: description text (a blank line starts a paragraph, `- ` a bullet), one
/// `= value | label | help` line per enum value, and `#` notes that are never shown. The header
/// of `components.conf` is the full grammar; `tools/configure.sh` reads the same one.
pub fn parse_catalogue(text: &str) -> Result<Vec<Comp>, String> {
    let mut out: Vec<Comp> = Vec::new();
    // a blank line was seen since the last description line, so the next one opens a paragraph
    let mut para = false;
    let mut group = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            continue;
        }
        if t.is_empty() {
            para = true;
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if !indented && t.starts_with('[') && t.ends_with(']') {
            group = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        if !indented && line.contains('|') {
            let f: Vec<&str> = line.split('|').map(|s| s.trim()).collect();
            if f.len() < 5 {
                return Err(format!("malformed catalogue line: {line}"));
            }
            let kind = if f[2] == "bool" {
                Kind::Bool
            } else if let Some(rest) = f[2].strip_prefix("enum:") {
                Kind::Enum(rest.split(',').map(|s| s.trim().to_string()).collect())
            } else {
                return Err(format!("unknown component type '{}'", f[2]));
            };
            out.push(Comp {
                id: f[0].into(),
                var: f[1].into(),
                kind,
                default: f[3].into(),
                title: f[4].into(),
                desc: String::new(),
                choices: Vec::new(),
                value: f[3].into(),
                group: if group.is_empty() {
                    "Options".into()
                } else {
                    group.clone()
                },
                risk: String::new(),
                start: String::new(),
                needs: Vec::new(),
                recommend: String::new(),
            });
            para = false;
        } else if indented {
            let Some(last) = out.last_mut() else { continue };
            if let Some(rest) = t.strip_prefix("! ") {
                if !last.risk.is_empty() {
                    last.risk.push(' ');
                }
                last.risk.push_str(rest.trim());
                continue;
            }
            if let Some(rest) = t.strip_prefix("+ ") {
                last.start = rest.trim().to_string();
                continue;
            }
            if let Some(rest) = t.strip_prefix("& ") {
                last.needs.push(rest.trim().to_string());
                continue;
            }
            if let Some(rest) = t.strip_prefix("* ") {
                if !last.recommend.is_empty() {
                    last.recommend.push(' ');
                }
                last.recommend.push_str(rest.trim());
                continue;
            }
            if let Some(rest) = t.strip_prefix('=') {
                let f: Vec<&str> = rest.splitn(3, '|').map(str::trim).collect();
                if f.len() < 3 || f.iter().any(|x| x.is_empty()) {
                    return Err(format!("malformed choice line under '{}': {t}", last.id));
                }
                last.choices.push(Choice {
                    value: f[0].into(),
                    label: f[1].into(),
                    help: f[2].into(),
                });
                continue;
            }
            if !last.desc.is_empty() {
                last.desc.push_str(if para {
                    "\n\n"
                } else if t.starts_with("- ") {
                    "\n"
                } else {
                    " "
                });
            }
            last.desc.push_str(t);
            para = false;
        }
    }
    if out.is_empty() {
        return Err("catalogue contained no components".into());
    }
    for c in &out {
        for n in &c.needs {
            if !out
                .iter()
                .any(|d| &d.id == n && matches!(d.kind, Kind::Bool))
            {
                return Err(format!(
                    "'{}' needs '{n}', which is not a yes/no option",
                    c.id
                ));
            }
        }
        if !c.valid(&c.default) {
            return Err(format!("default '{}' invalid for '{}'", c.default, c.id));
        }
        // Every value the drop-down can hold gets a label and a sentence, and nothing else does.
        // A bare `wm1a` in a picker is the thing this format exists to stop.
        match &c.kind {
            Kind::Bool if !c.choices.is_empty() => {
                return Err(format!("'{}' is a bool and cannot have choice lines", c.id));
            }
            Kind::Enum(vals) => {
                let named: Vec<&str> = c.choices.iter().map(|x| x.value.as_str()).collect();
                if named != vals.iter().map(String::as_str).collect::<Vec<_>>() {
                    return Err(format!(
                        "'{}' needs one '= value | label | help' line per value, in the order {}",
                        c.id,
                        vals.join(",")
                    ));
                }
            }
            Kind::Bool => {}
        }
        // On by default and `usual`, or off and `everything`: the other way round changes nothing.
        let start_ok = matches!(c.kind, Kind::Bool)
            && [(USUAL, "1"), ("everything", "0")].contains(&(&c.start, &c.default));
        if !c.start.is_empty() && !start_ok {
            return Err(format!(
                "'{}': `+ {}` is not a starting point for a bool",
                c.id, c.start
            ));
        }
    }
    Ok(out)
}

/// The file the device reads back. Every non-comment line is a bare `KEY=VALUE`, because the
/// device side greps for exactly that shape and ignores anything else.
pub fn conf_text(comps: &[Comp], channel: &str) -> String {
    let mut s = String::new();
    s.push_str("# cinder_components.conf - generated by cinder-installer; do not edit by hand.\n");
    s.push_str("# Read (never sourced) by install_cinderhome.sh on the device.\n");
    s.push_str(&format!("# channel: {channel}\n"));
    s.push_str(&format!("# installer: {}\n", crate::VERSION));
    for c in comps {
        s.push_str(&format!("\n# {}\n{}={}\n", c.title, c.var, c.value));
    }
    s
}

/// Start a first install from the sound choices a leftover Walkman One settings file records
/// (`CFW/settings.txt`, `device::W1_DIR`), so a player that ran it keeps the sound it had:
///
/// - `GMD=1` (its lower-gain mode, which is the NW-WM1A volume table) -> volume curve `wm1a`;
/// - `PMD=0` (a Plus mode unless Hold is on at boot) -> sound signature `pv1` or `pv2` by `PMV`,
///   `2` when `PMV` is missing or not 1, as its own boot script defaults it.
///
/// Nothing else in the file reaches the sound on a player without Walkman One
/// (`analysis/RE_walkmanone_tunings.md`): its signatures change identity only, its region change
/// is what Cinder's default curve already does, and `DIM` loads the same data either way. Lines are
/// read the way its script reads them (`KEY=value` at the start of a line), forgiving `\r` and
/// spaces. Returns one line per option it set, for the person installing.
pub fn apply_walkman_one(comps: &mut [Comp], settings: &str) -> Vec<String> {
    let get = |key: &str| {
        settings
            .lines()
            .filter_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .next()
    };
    let mut picks = Vec::new();
    if get("GMD") == Some("1") {
        picks.push(("CINDER_VOLTABLE", "wm1a"));
    }
    if get("PMD") == Some("0") {
        picks.push((
            "CINDER_SIGNATURE",
            if get("PMV") == Some("1") {
                "pv1"
            } else {
                "pv2"
            },
        ));
    }
    let mut said = Vec::new();
    for (var, v) in picks {
        if let Some(c) = comps.iter_mut().find(|c| c.var == var) {
            if c.valid(v) {
                c.value = v.to_string();
                said.push(format!("{}: {}", c.title, c.label_of(v)));
            }
        }
    }
    said
}

/// Re-apply the choices recorded in a `cinder_components.conf` already on the player.
///
/// This is what makes UPDATE different from INSTALL: an update must not silently reset a user
/// back to catalogue defaults, and the answers are already sitting on the drive from last time.
/// Unknown keys and values the current catalogue rejects are ignored rather than fatal — the
/// file may have been written by an older installer whose catalogue differed.
///
/// Returns the number of components it actually set.
pub fn apply_saved(comps: &mut [Comp], text: &str) -> usize {
    let mut n = 0;
    // An option this player was never asked about stays off, as it is now.
    for c in comps.iter_mut().filter(|c| c.start == USUAL) {
        c.value = "0".into();
    }
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if let Some(c) = comps.iter_mut().find(|c| c.var == k) {
            if c.valid(v) {
                c.value = v.to_string();
                n += 1;
            }
        }
    }
    // A player installed before the channel was a choice has no CINDER_CHANNEL line, only the
    // `# channel:` stamp. Without this an Update would quietly move a developer install to stable.
    if !text
        .lines()
        .any(|l| l.trim_start().starts_with("CINDER_CHANNEL="))
    {
        if let (Some(ch), Some(c)) = (
            saved_stamp(text).0,
            comps.iter_mut().find(|c| c.var == "CINDER_CHANNEL"),
        ) {
            if c.valid(&ch) {
                c.value = ch;
                n += 1;
            }
        }
    }
    n
}

/// The `# channel:` / `# installer:` breadcrumbs a previous run left in the conf. Either may be
/// absent — installers before this one wrote only the channel.
pub fn saved_stamp(text: &str) -> (Option<String>, Option<String>) {
    let get = |key: &str| {
        text.lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(key).map(|v| v.trim().to_string()))
            .filter(|v| !v.is_empty())
    };
    (get("# channel:"), get("# installer:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# a comment
power | CINDER_POWER | bool | 1 | Power off / Restart menu
    Installs cinder-power.
    Second line.

signature | CINDER_SIGNATURE | enum:stock,pv1,pv2 | stock | Audio sound signature
    Patches three bytes.
    = stock | Sony standard | No change.
    = pv1   | Plus v1       | Walkman One's first.
    = pv2   | Plus v2       | Walkman One's second.

    Second paragraph.
    # a developer note, never shown
";

    const GROUPED: &str = "\
[Library]
search | CINDER_SEARCH | bool | 1 | Search
    Finds things.
    ! Nothing outside Cinder.
    + usual
scrobble | CINDER_SCROBBLE | bool | 1 | Scrobble
    Logs plays.
[Sound]
preload | CINDER_PRELOAD | bool | 0 | Preload
    Sound everywhere.
    ! Edits a start-up script.
    ! Undo: untick it.
    + everything
    * Crossfeed needs it.
";

    #[test]
    fn groups_risks_and_starting_points() {
        let mut c = parse_catalogue(GROUPED).unwrap();
        assert_eq!(
            (c[0].group.as_str(), c[2].group.as_str()),
            ("Library", "Sound")
        );
        assert_eq!(c[2].risk, "Edits a start-up script. Undo: untick it.");
        assert_eq!(c[2].recommend, "Crossfeed needs it.");
        assert!(c[0].recommend.is_empty());
        assert!(
            !c[0].desc.contains('!') && !c[2].desc.contains('+') && !c[2].desc.contains('*'),
            "not description text"
        );
        for (start, want) in [
            (Start::Basics, ["0", "1", "0"]),
            (Start::Cinder, ["1", "1", "0"]),
            (Start::Everything, ["1", "1", "1"]),
        ] {
            apply_start(&mut c, start);
            assert_eq!([0, 1, 2].map(|i| c[i].value.as_str()), want, "{start:?}");
        }
        for bad in [
            "x | X | enum:a,b | a | X\n    = a | A | a\n    = b | B | b\n    + usual\n",
            "x | X | bool | 0 | X\n    + usual\n",
            "x | X | bool | 1 | X\n    + everything\n",
        ] {
            assert!(parse_catalogue(bad).is_err(), "{bad}");
        }
    }

    /// On by default for a new install (12-28); an Update keeps an answer, and what the player was
    /// never asked about stays off. What can keep a player from starting is never on by itself.
    #[test]
    fn most_options_start_on_and_an_update_adds_none() {
        let mut c =
            parse_catalogue(include_str!("../../cinder-home/deploy/components.conf")).unwrap();
        let on = |c: &[Comp]| -> Vec<String> {
            let on = c.iter().filter(|c| c.start == USUAL && c.is_on());
            on.map(|c| c.id.clone()).collect()
        };
        apply_start(&mut c, Start::Cinder);
        let usual = [
            "search",
            "audiobooks",
            "preview",
            "atrac",
            "fmrec",
            "preload",
            "bt-aac",
            "wifi",
        ];
        assert_eq!(on(&c), usual);
        assert!(
            apply_needs(&mut c).is_empty(),
            "the defaults need nothing more"
        );
        for start in Start::ALL {
            apply_start(&mut c, start);
            for id in ["kernel", "llusbdac", "fast-boot"] {
                assert!(!c.iter().find(|c| c.id == id).unwrap().is_on(), "{id}");
            }
        }
        apply_start(&mut c, Start::Cinder);
        apply_saved(&mut c, "CINDER_FM=1\nCINDER_SEARCH=1\nCINDER_WIFI=0\n");
        assert_eq!(on(&c), ["search"]);
        assert!(c.iter().find(|c| c.id == "themes").unwrap().is_on());
    }

    #[test]
    fn what_an_option_needs_is_switched_on_with_it() {
        let mut c =
            parse_catalogue(include_str!("../../cinder-home/deploy/components.conf")).unwrap();
        let set = |c: &mut [Comp], id: &str, v: &str| {
            c.iter_mut().find(|x| x.id == id).unwrap().value = v.into()
        };
        let get = |c: &[Comp], id: &str| c.iter().find(|x| x.id == id).unwrap().value.clone();
        set(&mut c, "preload", "0");
        set(&mut c, "bt-aac", "0");
        set(&mut c, "bt-sbc-xq", "1");
        let turned = apply_needs(&mut c);
        assert_eq!(
            (get(&c, "bt-aac"), get(&c, "preload")),
            ("1".into(), "1".into()),
            "a chain of two"
        );
        assert_eq!(turned.len(), 2);
        assert!(apply_needs(&mut c).is_empty(), "nothing left to switch on");
        assert!(
            parse_catalogue("a | A | bool | 0 | A\n    & nope\n").is_err(),
            "an unknown need"
        );
    }

    /// The real catalogue: every component has a group and says what it changes.
    #[test]
    fn the_shipped_catalogue_is_grouped_and_explained() {
        let c = parse_catalogue(include_str!("../../cinder-home/deploy/components.conf")).unwrap();
        for x in &c {
            assert_ne!(x.group, "Options", "{} has no group", x.id);
            assert!(!x.risk.is_empty(), "{} does not say what it changes", x.id);
        }
        let mut g: Vec<&str> = c.iter().map(|x| x.group.as_str()).collect();
        g.dedup();
        assert!(g.len() >= 4);
    }

    #[test]
    fn parses_both_kinds() {
        let c = parse_catalogue(SAMPLE).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].id, "power");
        assert_eq!(c[0].var, "CINDER_POWER");
        assert!(matches!(c[0].kind, Kind::Bool));
        assert_eq!(c[0].value, "1");
        assert_eq!(c[1].allowed(), vec!["stock", "pv1", "pv2"]);
    }

    #[test]
    fn description_lines_attach_to_owner() {
        let c = parse_catalogue(SAMPLE).unwrap();
        assert!(c[0].desc.contains("Installs cinder-power."));
        assert!(c[0].desc.contains("Second line."));
        assert!(!c[0].desc.contains("Patches three bytes."));
        assert!(c[1].desc.contains("Patches three bytes."));
    }

    #[test]
    fn cycle_wraps_and_stays_valid() {
        let mut c = parse_catalogue(SAMPLE).unwrap();
        let sig = &mut c[1];
        assert_eq!(sig.value, "stock");
        sig.cycle();
        assert_eq!(sig.value, "pv1");
        sig.cycle();
        assert_eq!(sig.value, "pv2");
        sig.cycle();
        assert_eq!(sig.value, "stock");
        assert!(sig.valid(&sig.value));
    }

    #[test]
    fn bool_toggles() {
        let mut c = parse_catalogue(SAMPLE).unwrap();
        assert_eq!(c[0].shown(), "on");
        c[0].cycle();
        assert_eq!(c[0].value, "0");
        assert_eq!(c[0].shown(), "off");
    }

    // ── what the person installing reads ───────────────────────────────────────────────────

    #[test]
    fn lines_join_paragraphs_split_and_notes_vanish() {
        let c = parse_catalogue(SAMPLE).unwrap();
        assert_eq!(
            c[0].desc, "Installs cinder-power. Second line.",
            "wrapped lines join with a space"
        );
        assert_eq!(c[1].desc, "Patches three bytes.\n\nSecond paragraph.");
        assert!(!c[1].desc.contains("developer note"));
        let b =
            parse_catalogue("a | A | bool | 1 | T\n    One.\n    - first\n    - second\n").unwrap();
        assert_eq!(
            b[0].desc, "One.\n- first\n- second",
            "a bullet starts its own line"
        );
    }

    #[test]
    fn choices_are_labelled_and_the_current_one_is_marked() {
        let mut c = parse_catalogue(SAMPLE).unwrap();
        let sig = &mut c[1];
        assert_eq!(sig.shown(), "Sony standard (default)");
        sig.value = "pv2".into();
        assert_eq!(sig.shown(), "Plus v2");
        assert_eq!(
            sig.explain("*", "-"),
            "Patches three bytes.\n\n\
             - Sony standard (default) — No change.\n\
             - Plus v1 — Walkman One's first.\n\
             * Plus v2 — Walkman One's second.\n\n\
             Second paragraph."
        );
        assert_eq!(
            c[0].explain("*", "-"),
            c[0].desc,
            "a bool has no choice list"
        );
    }

    #[test]
    fn every_enum_value_needs_exactly_one_choice_line() {
        let head = "s | S | enum:a,b | a | T\n    Text.\n";
        assert!(
            parse_catalogue(&format!("{head}    = a | A | x\n")).is_err(),
            "b has no label"
        );
        assert!(
            parse_catalogue(&format!("{head}    = a | A | x\n    = c | C | x\n")).is_err(),
            "c is not a value"
        );
        assert!(
            parse_catalogue(&format!("{head}    = a | A\n    = b | B | x\n")).is_err(),
            "a has no help"
        );
        assert!(parse_catalogue(&format!("{head}    = a | A | x\n    = b | B | y\n")).is_ok());
        assert!(
            parse_catalogue("p | P | bool | 1 | T\n    = 1 | On | x\n").is_err(),
            "not on a bool"
        );
    }

    /// The catalogue this installer actually embeds. Its text is written for the person
    /// installing, and these words are the RE notes it used to be made of (2026-10-05: the
    /// owner called them "terrible" and "overly complicated"). They belong in the `#` notes.
    #[test]
    fn the_real_catalogue_speaks_plainly() {
        let comps =
            parse_catalogue(crate::CATALOGUE.expect("components.conf is embedded")).unwrap();
        for c in &comps {
            let shown = format!("{} {}", c.title, c.explain("*", "-"));
            for jargon in [
                "/proc",
                "/data/",
                "/system",
                "hw:0",
                "setuid",
                "SHA-256",
                "libaudiohal",
                ".so ",
                "I2C",
                "ALSA",
                "regmon",
            ] {
                assert!(
                    !shown.contains(jargon),
                    "'{}' shows '{jargon}' to the person installing",
                    c.id
                );
            }
            let words = shown.split_whitespace().count();
            assert!(
                words <= 180,
                "'{}' is {words} words — say less, put the rest in a # note",
                c.id
            );
        }
    }

    /// Languages are one checkbox each, English ticked and the rest not, in the shape
    /// install_cinderhome.sh reads without knowing the list: CINDER_LANG_<TAG>=1.
    #[test]
    fn languages_are_checkboxes_with_english_ticked() {
        let mut comps =
            parse_catalogue(crate::CATALOGUE.expect("components.conf is embedded")).unwrap();
        let langs: Vec<usize> = (0..comps.len())
            .filter(|&i| comps[i].var.starts_with("CINDER_LANG_"))
            .collect();
        assert!(langs.len() >= 2, "English and at least one translation");
        for &i in &langs {
            assert!(comps[i].kind == Kind::Bool, "{} is a checkbox", comps[i].id);
            assert_eq!(comps[i].is_on(), comps[i].var == "CINDER_LANG_EN");
        }
        let zh = comps
            .iter()
            .position(|c| c.var == "CINDER_LANG_ZH_CN")
            .unwrap();
        comps[zh].cycle();
        let conf = conf_text(&comps, "stable");
        assert!(conf.contains("CINDER_LANG_EN=1") && conf.contains("CINDER_LANG_ZH_CN=1"));
        assert_eq!(
            languages_shown(&comps),
            "English, 简体中文 (Simplified Chinese)"
        );
        for c in comps.iter_mut().filter(|c| c.is_language()) {
            c.value = "0".into();
        }
        assert_eq!(languages_shown(&comps), "English", "none ticked is English");
        assert_eq!(comps[zh].language_native(), "简体中文");
    }

    /// The Audiobooks option is a number on its own in the picker, like FM radio, and the answer
    /// reaches the device in `cinder_components.conf`.
    #[test]
    fn audiobooks_is_an_option_of_its_own_and_its_answer_is_written() {
        let mut comps =
            parse_catalogue(crate::CATALOGUE.expect("components.conf is embedded")).unwrap();
        let fm = comps
            .iter()
            .position(|c| c.id == "fm")
            .expect("fm is offered");
        let i = comps
            .iter()
            .position(|c| c.id == "audiobooks")
            .expect("audiobooks is offered");
        assert_ne!(i, fm, "its own row");
        assert_eq!(comps[i].var, "CINDER_AUDIOBOOKS");
        assert!(comps[i].is_on());
        assert!(conf_text(&comps, "stable").contains("CINDER_AUDIOBOOKS=1"));
        comps[i].cycle();
        assert!(!comps[i].is_on());
        assert!(conf_text(&comps, "stable").contains("CINDER_AUDIOBOOKS=0"));
        // What the person installing reads says what they get and what it costs them.
        let text = comps[i].explain("on", "off");
        assert!(text.contains("Audiobooks to Places"), "{text}");
        assert!(text.contains("no longer appear among your songs"), "{text}");
    }

    #[test]
    fn generated_conf_is_parseable_key_values() {
        let c = parse_catalogue(SAMPLE).unwrap();
        let t = conf_text(&c, "stable");
        assert!(t.contains("CINDER_POWER=1"));
        assert!(t.contains("CINDER_SIGNATURE=stock"));
        for line in t
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let (k, v) = line.split_once('=').expect("KEY=VALUE");
            assert!(
                k.chars().all(|ch| ch.is_ascii_uppercase() || ch == '_'),
                "{k}"
            );
            assert!(
                v.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
                "{v}"
            );
        }
    }

    #[test]
    fn rejects_bad_catalogue() {
        assert!(parse_catalogue("").is_err());
        assert!(parse_catalogue("a | B | wat | 1 | T").is_err());
        assert!(parse_catalogue("a | B | bool | 7 | T").is_err());
    }

    // ── update: re-reading the answers already on the player ───────────────────────────────

    /// An install from before the channel was a choice carries only the stamp; an Update keeps it.
    /// A CINDER_CHANNEL line, when there is one, wins over the stamp.
    #[test]
    fn the_channel_comes_back_from_the_old_stamp() {
        let mut c =
            parse_catalogue(crate::CATALOGUE.expect("components.conf is embedded")).unwrap();
        let ch = |c: &[Comp]| {
            c.iter()
                .find(|x| x.var == "CINDER_CHANNEL")
                .unwrap()
                .value
                .clone()
        };
        apply_saved(&mut c, "# channel: dev\nCINDER_BATTERY=1\n");
        assert_eq!(ch(&c), "dev");
        apply_saved(&mut c, "# channel: dev\nCINDER_CHANNEL=stable\n");
        assert_eq!(ch(&c), "stable");
        apply_saved(&mut c, "# channel: nonsense\n");
        assert_eq!(
            ch(&c),
            "stable",
            "a stamp that is not a channel changes nothing"
        );
    }

    /// Walkman One's gain and Plus-mode settings carry over to the two options that reproduce
    /// them; its defaults, and everything that does not reach the sound, change nothing.
    #[test]
    fn walkman_one_sound_settings_carry_over() {
        let fresh = || parse_catalogue(crate::CATALOGUE.expect("embedded")).unwrap();
        let val = |c: &[Comp], var: &str| c.iter().find(|x| x.var == var).unwrap().value.clone();

        // The settings as the owner's player has them: Normal by default, normal gain.
        let mut c = fresh();
        let said = apply_walkman_one(
            &mut c,
            "SIG=3\r\nREG=MX3\r\nPMV=2\r\nPMD=1\r\nGMD=0\r\nDIM=0\r\n",
        );
        assert!(said.is_empty(), "{said:?}");
        assert_eq!(val(&c, "CINDER_VOLTABLE"), "stock");
        assert_eq!(val(&c, "CINDER_SIGNATURE"), "stock");

        let mut c = fresh();
        let said = apply_walkman_one(&mut c, "# comment GMD=1\nGMD=1\nPMD=0\nPMV=1\n");
        assert_eq!(val(&c, "CINDER_VOLTABLE"), "wm1a");
        assert_eq!(val(&c, "CINDER_SIGNATURE"), "pv1");
        assert_eq!(said.len(), 2);
        assert!(said[0].contains("NW-WM1A"), "{said:?}");

        // Its script falls back to Plus v2 when PMV is missing or not 1.
        for pmv in ["", "PMV=2\n", "PMV=7\n"] {
            let mut c = fresh();
            apply_walkman_one(&mut c, &format!("PMD=0\n{pmv}"));
            assert_eq!(val(&c, "CINDER_SIGNATURE"), "pv2", "with {pmv:?}");
        }
        // A key only counts at the start of a line.
        let mut c = fresh();
        assert!(apply_walkman_one(&mut c, "XGMD=1\n GMD=1\n").is_empty());
    }

    #[test]
    fn saved_answers_come_back() {
        let mut c = parse_catalogue(SAMPLE).unwrap();
        let saved = "# channel: dev\nCINDER_POWER=0\nCINDER_SIGNATURE=pv2\n";
        assert_eq!(apply_saved(&mut c, saved), 2);
        assert_eq!(c[0].value, "0");
        assert_eq!(c[1].value, "pv2");
    }

    /// An update must round-trip: what one run writes, the next run must read back unchanged.
    /// This is the whole contract that lets "Update" keep a user's choices.
    #[test]
    fn a_written_conf_reloads_to_the_same_answers() {
        let mut a = parse_catalogue(SAMPLE).unwrap();
        a[0].value = "0".into();
        a[1].value = "pv1".into();
        let text = conf_text(&a, "stable");

        let mut b = parse_catalogue(SAMPLE).unwrap();
        assert_eq!(apply_saved(&mut b, &text), 2);
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.value, y.value, "{} did not round-trip", x.id);
        }
    }

    /// A conf written by an older installer can name components this build has dropped, or carry
    /// a value the catalogue no longer allows. Neither is a reason to refuse to update.
    #[test]
    fn unknown_keys_and_stale_values_are_skipped_not_fatal() {
        let mut c = parse_catalogue(SAMPLE).unwrap();
        let saved = "CINDER_GONE=1\nCINDER_SIGNATURE=pv9\nCINDER_POWER=0\nrubbish\n";
        assert_eq!(
            apply_saved(&mut c, saved),
            1,
            "only CINDER_POWER is applicable"
        );
        assert_eq!(c[0].value, "0");
        assert_eq!(
            c[1].value, "stock",
            "an invalid value leaves the default alone"
        );
    }

    #[test]
    fn the_stamp_is_read_back_when_present() {
        let c = parse_catalogue(SAMPLE).unwrap();
        let (ch, ver) = saved_stamp(&conf_text(&c, "dev"));
        assert_eq!(ch.as_deref(), Some("dev"));
        assert_eq!(ver.as_deref(), Some(crate::VERSION));

        let (ch, ver) = saved_stamp("CINDER_POWER=1\n");
        assert_eq!(ch, None);
        assert_eq!(
            ver, None,
            "an older conf has no installer stamp and that is not an error"
        );
    }
}
