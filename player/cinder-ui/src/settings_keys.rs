//! Every setting a listener can change, for the settings page on the themes site: which line of
//! which file it is, its words, what it accepts and its default, for v0.4 and for v0.5. The site
//! gets it as `settings.json` from `cinder-host --site`, so the page has no list of its own.
//!
//! The names and choices come from the player's own lists where it has one. The rest is written
//! here and held to the player by tests: cinder-app5 (`settings_list.rs`) compares the labels,
//! choices and defaults with its Settings pages, and cinder-ffi (`settings_example.rs`) loads every
//! value here and checks that it is saved back the same.
//!
//! Not here on purpose: what the player writes for itself (volume, shuffle, repeat, pins, saved
//! sounds, the FM dial), what the file does not hold (battery care, line out, the paired devices and
//! networks), the time zone (its value depends on the player's clock), the Wi-Fi drive's code, and
//! the Library's lists and their order, which are dragged on the player.

use crate::json::json_str;
use crate::lib5::View;
use crate::look::NP_KEYS;
use crate::np5::Tool;
use crate::{advanced, bluetooth, dac_eq, data, eq, hp_eq, i18n, nav, nc, shuffle, soundscape};
use crate::{style, theme, viz, vizcfg, vol_curve};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ver {
    V4,
    V5,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 0 or 1.
    Switch,
    /// One bit of a number that holds several switches.
    Bit(u8),
    /// One of these values, shown by these words.
    Choice(Vec<(String, String)>),
    /// A whole number, and the step a hand moves it by.
    Slider {
        lo: i32,
        hi: i32,
        step: i32,
    },
    /// Numbers joined by commas, one per name.
    Bands {
        names: Vec<String>,
        lo: i32,
        hi: i32,
        step: i32,
    },
    /// Seven steps that never go down (`vol_curve.rs`).
    Curve,
    /// Words joined by commas, one per name, each one of these values.
    Each {
        names: Vec<String>,
        options: Vec<(String, String)>,
    },
    /// Two to five of these values, in order, joined by commas.
    Tools(Vec<(String, String)>),
    /// `07:30`.
    Time,
    /// Minutes after midnight.
    Minutes,
    /// A theme's id; `true`: may also be empty, for the day's.
    Theme(bool),
    /// `own`, or a palette's id (v0.5); a palette's id (v0.4).
    Colours,
    /// `#1a2b3c`, or empty for none.
    Colour,
    Palette,
    /// A file's name in this folder of the player's storage, or empty.
    File(&'static str),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Setting {
    /// The line's name. `v5_` keys are in `cinder_v5.conf`, the rest in `cinder_settings.conf`.
    /// `{theme}` stands for the day's theme.
    pub key: String,
    pub page: &'static str,
    pub group: &'static str,
    pub label: String,
    pub help: &'static str,
    pub kind: Kind,
    /// What the player uses when the line is missing or cannot be used. For a [`Kind::Bit`], the
    /// bit's own: 0.
    pub default: String,
    /// How the number is shown: `half-db` (two to a decibel), `balance`, `%`.
    pub unit: &'static str,
    /// The older key v0.5 reads while this one is not written.
    pub also: &'static str,
}

/// The list being written: the page and group the next settings go under.
struct List {
    page: &'static str,
    group: &'static str,
    all: Vec<Setting>,
}

impl List {
    fn at(&mut self, page: &'static str, group: &'static str) {
        (self.page, self.group) = (page, group);
    }

    fn put(
        &mut self,
        key: &str,
        label: &str,
        help: &'static str,
        kind: Kind,
        default: impl ToString,
    ) -> &mut Setting {
        self.all.push(Setting {
            key: key.into(),
            page: self.page,
            group: self.group,
            label: label.into(),
            help,
            kind,
            default: default.to_string(),
            unit: "",
            also: "",
        });
        self.all.last_mut().expect("just pushed")
    }

    fn switch(&mut self, key: &str, label: &str, help: &'static str, on: bool) {
        self.put(key, label, help, Kind::Switch, u8::from(on));
    }

    fn bit(&mut self, key: &str, bit: u8, label: &str, help: &'static str) {
        self.put(key, label, help, Kind::Bit(bit), 0);
    }

    fn pick(
        &mut self,
        key: &str,
        label: &str,
        help: &'static str,
        options: Vec<(String, String)>,
        default: &str,
    ) -> &mut Setting {
        self.put(key, label, help, Kind::Choice(options), default)
    }

    fn bands(&mut self, key: &str, label: &str, help: &'static str, kind: Kind, default: String) {
        self.put(key, label, help, kind, default).unit = "half-db";
    }
}

fn words(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|o| (o.0.into(), o.1.into())).collect()
}

/// Names whose place in the list is the value.
fn counted<S: ToString>(all: impl IntoIterator<Item = S>) -> Vec<(String, String)> {
    all.into_iter()
        .enumerate()
        .map(|(i, n)| (i.to_string(), n.to_string()))
        .collect()
}

/// "FLAT" as a word.
fn nice(s: &str) -> String {
    let low = s.to_lowercase();
    let mut it = low.chars();
    it.next()
        .map(|c| c.to_uppercase().collect::<String>() + it.as_str())
        .unwrap_or_default()
}

fn joined<T: ToString>(v: &[T]) -> String {
    v.iter().map(T::to_string).collect::<Vec<_>>().join(",")
}

const NEVER: (&str, &str) = ("0", "Never");
const SCREEN_OFF: [(&str, &str); 5] = [
    NEVER,
    ("15", "15 s"),
    ("30", "30 s"),
    ("60", "1 min"),
    ("120", "2 min"),
];
const AUTO_OFF: [(&str, &str); 4] = [NEVER, ("15", "15 min"), ("30", "30 min"), ("60", "1 h")];
const RESPONSE: [(&str, &str); 4] = [
    ("3", "Raw"),
    ("1", "Fast"),
    ("0", "Normal"),
    ("2", "Smooth"),
];
const RANGE: [(&str, &str); 4] = [
    ("2", "36 dB"),
    ("1", "48 dB"),
    ("0", "60 dB"),
    ("3", "72 dB"),
];
const MONO_OPTION: &str = "Needs the installer’s mono and soundscapes option";
const CURVE_OPTION: &str = "Needs the installer’s volume curve option";

/// Every setting of one version, in the order the page shows them.
pub fn list(v: Ver) -> Vec<Setting> {
    let mut l = List {
        page: "",
        group: "",
        all: Vec::new(),
    };
    match v {
        Ver::V4 => look_v4(&mut l),
        Ver::V5 => look_v5(&mut l),
    }
    visualiser(&mut l, v);
    sound(&mut l, v);
    playback(&mut l, v);
    match v {
        Ver::V4 => library_v4(&mut l),
        Ver::V5 => library_v5(&mut l),
    }
    power(&mut l, v);
    bluetooth(&mut l, v);
    wifi(&mut l, v);
    l.at("System", "");
    let tags = i18n::Language::ALL.map(|g| (g.tag().to_string(), g.name().to_string()));
    l.pick(
        "language",
        "Language",
        "One the installer did not put on the player shows as English",
        tags.into(),
        "en",
    );
    if v == Ver::V5 {
        l.pick(
            "v5_usb_cable",
            "When a cable is in",
            "From a computer. A charger only charges",
            words(&[
                ("ask", "Ask"),
                ("storage", "Storage"),
                ("charge", "Charge only"),
            ]),
            "ask",
        );
    }
    l.all
}

fn look_v4(l: &mut List) {
    l.at("Display", "");
    let brightness = Kind::Slider {
        lo: 1,
        hi: 5,
        step: 1,
    };
    l.put("brightness", "Brightness", "", brightness, 4);
    let styles = style::Style::ALL.map(|s| (s.token().to_string(), nice(s.token())));
    l.pick("style", "Style", "", styles.into(), "cinder");
    l.put(
        "palette",
        "Palette",
        "Cinder’s own, or a file in cinder_palettes",
        Kind::Palette,
        "cinder",
    );
    accent(l);
    // Before the text size: Big view sets one of its own (130 % on, 100 % off), and the size line
    // after it changes that.
    l.switch("big_view", "Big view", "Bigger text and buttons", true);
    let sizes = crate::text::SCALE_STEPS.map(|p| (p.to_string(), format!("{p} %")));
    l.pick("ui_scale", "Text size", "", sizes.into(), "130");
    l.switch(
        "big_bar",
        "Bigger top bar",
        "With Big view: clock, battery and menu",
        false,
    );
    l.switch(
        "big_icons",
        "Bigger icons",
        "With Big view: arrows and symbols",
        false,
    );
    l.pick(
        "volume_hud",
        "Volume readout",
        "",
        words(&[("full", "Full"), ("minimal", "Minimal")]),
        "full",
    );
    l.at("Display", "Night");
    l.switch(
        "night_sched",
        "Night by the clock",
        "Off: the player starts in Day",
        false,
    );
    l.put("night_from", "Night starts", "", Kind::Minutes, 1260);
    l.put("night_until", "Night ends", "", Kind::Minutes, 420);

    l.at("Now Playing", "");
    let swipes = [
        ("off", "Off"),
        ("menu", "Menu"),
        ("sound", "Sound"),
        ("eq", "Equalizer"),
        ("upnext", "Up Next"),
        ("bluetooth", "Bluetooth"),
        ("library", "Library"),
        ("folders", "Folders"),
    ];
    l.pick("np_swipe_up", "Swipe up", "", words(&swipes), "off");
    l.pick("np_swipe_down", "Swipe down", "", words(&swipes), "off");
    l.pick(
        "np_button",
        "Now Playing button",
        "The third one along the bottom",
        words(&[
            ("bluetooth", "Bluetooth"),
            ("sound", "Sound"),
            ("eq", "Equalizer"),
            ("menu", "Menu"),
        ]),
        "bluetooth",
    );
    for (key, label, help) in [
        ("np_back", "Back arrow", "Top left, like the edge swipe"),
        ("np_count", "Track number", "Its place in what is playing"),
        (
            "np_lyrics",
            "Lyrics button",
            "Top left, when the song has lyrics",
        ),
        (
            "np_tint",
            "Cover colours",
            "The background comes from the album art",
        ),
        (
            "np_night_cover",
            "Big cover at night",
            "The full cover, dimmed, instead of the small one",
        ),
        (
            "np_big_cover",
            "Big cover",
            "In the Nocturne style, full width",
        ),
    ] {
        l.switch(key, label, help, false);
    }
    l.at("Buttons and gestures", "");
    l.switch(
        "quick_settings",
        "Pull-down panel",
        "Swipe down from the top of the screen",
        false,
    );
    l.switch(
        "hold_buttons",
        "Hold locks the buttons",
        "Headphone buttons still work",
        false,
    );
    l.switch(
        "menu_icons",
        "Menu icons",
        "In the Menu and the pull-down panel",
        false,
    );
}

fn accent(l: &mut List) {
    l.pick(
        "accent",
        "Accent",
        "For palettes that leave it to you",
        counted(theme::Accent::ALL.map(|a| nice(a.name()))),
        "0",
    );
}

fn look_v5(l: &mut List) {
    l.at("Look", "");
    l.pick(
        "v5_size",
        "Size",
        "Text, rows and buttons",
        words(&[("big", "Big"), ("huge", "Huge")]),
        "big",
    );
    let brightness = Kind::Slider {
        lo: 1,
        hi: 5,
        step: 1,
    };
    l.put("brightness", "Brightness", "", brightness, 3);
    l.put(
        "v5_theme",
        "Theme",
        "Layout, type and shapes. Cinder’s own, or a folder in cinder_themes",
        Kind::Theme(false),
        "cinder",
    )
    .also = "style";
    l.put(
        "v5_colours",
        "Colours",
        "The theme’s own, or any palette",
        Kind::Colours,
        "own",
    )
    .also = "palette";
    accent(l);
    l.put(
        "v5_accent",
        "Your own accent",
        "Any colour, in place of the six. Made lighter or darker where it could not be read",
        Kind::Colour,
        "",
    );
    l.switch(
        "v5_accent_over",
        "Use your accent everywhere",
        "Also where a palette brings its own",
        false,
    );
    l.switch(
        "v5_top_bar",
        "Top bar",
        "Clock, battery, Places and the Shelf above every screen",
        false,
    );
    l.pick(
        "v5_edge",
        "Edge bar",
        "Letters to jump by, a scroll bar, or nothing at the list’s right edge",
        words(&[("az", "A–Z"), ("bar", "Scroll bar"), ("off", "Off")]),
        "az",
    );
    l.pick(
        "v5_lib_layout",
        "Library layout",
        "How the Library page is set out",
        words(&[
            ("", "As the theme has it"),
            ("tabs", "Tabs"),
            ("tabs-below", "Tabs below"),
            ("front", "Front page"),
            ("slim", "Slim"),
            ("name", "Name"),
        ]),
        "",
    );
    l.at("Look", "Night");
    l.switch(
        "night_sched",
        "Night by the clock",
        "Day or night: Auto. Off: the player starts in Day",
        false,
    );
    l.pick(
        "night_from",
        "Night starts",
        "For Auto",
        words(&[
            ("1200", "20:00"),
            ("1260", "21:00"),
            ("1320", "22:00"),
            ("1380", "23:00"),
        ]),
        "1320",
    );
    l.pick(
        "night_until",
        "Night ends",
        "For Auto",
        words(&[("360", "06:00"), ("420", "07:00"), ("480", "08:00")]),
        "420",
    );
    l.put(
        "v5_theme_night",
        "Theme at night",
        "Changes with Night, and back",
        Kind::Theme(true),
        "",
    );
    l.at("Look", "Adjust the theme");
    let own = ("", "Theme’s own");
    for ((key, ..), (label, help, [off, on])) in NP_KEYS.iter().zip(ADJUST) {
        l.pick(
            &format!("v5_adj.{{theme}}.{key}"),
            label,
            help,
            words(&[own, ("0", off), ("1", on)]),
            "",
        );
    }
}

/// Look ▸ Theme ▸ Adjust, in `NP_KEYS` order: label, help, and the words for 0 and 1.
pub const ADJUST: [(&str, &str, [&str; 2]); 7] = [
    (
        "Cover",
        "Whole shows all of it. Crop fills the width and gives the controls more room",
        ["Whole", "Crop"],
    ),
    ("Track number", "“3 / 12” between the times", ["Off", "On"]),
    (
        "Cover tint",
        "The background takes the cover’s colour",
        ["Off", "On"],
    ),
    (
        "Lyrics line",
        "The line being sung, over the cover",
        ["Off", "On"],
    ),
    ("Volume readout", "", ["Full", "Minimal"]),
    (
        "Big cover at night",
        "Off: small, with the song beside it",
        ["Off", "On"],
    ),
    (
        "Next songs at night",
        "Off: the middle stays dark",
        ["Off", "On"],
    ),
];

fn visualiser(l: &mut List, v: Ver) {
    l.at("Visualiser", "");
    if v == Ver::V5 {
        l.switch(
            "v5_viz_on",
            "Show the visualiser",
            "In the cover’s place. Tap the cover to swap them",
            false,
        );
    }
    let styles = (0..viz::COUNT).map(viz::name);
    l.pick("viz_kind", "Style", "", counted(styles), "0");
    match v {
        Ver::V4 => {
            l.pick(
                "viz_size",
                "On the cover",
                "",
                counted((0..viz::SIZE_COUNT).map(|i| nice(viz::size_name(i)))),
                "1",
            );
        }
        Ver::V5 => l.switch(
            "v5_viz_over",
            "Over the cover",
            "The cover stays, dimmed, behind it",
            false,
        ),
    }
    l.switch("viz_peaks", "Peak markers", "", false);
    l.pick("viz_response", "Response", "", words(&RESPONSE), "0");
    l.pick("viz_bands", "Bands", "", counted(vizcfg::BANDS), "2");
    l.pick(
        "viz_scale",
        "Level scale",
        "Auto follows the music, so quiet songs fill the bars",
        words(&[("0", "Auto"), ("1", "Fixed")]),
        "0",
    );
    l.pick("viz_range", "Range", "", words(&RANGE), "0");
    l.pick(
        "viz_rate",
        "Frame rate",
        "Times a second. More costs more battery",
        counted((0..vizcfg::RATE_COUNT).map(vizcfg::rate_from_index)),
        "0",
    );
    if v == Ver::V4 {
        l.pick(
            "viz_interp",
            "Curve",
            "",
            words(&[("0", "Smooth"), ("1", "Linear")]),
            "0",
        );
        l.pick(
            "viz_window",
            "Time window",
            "",
            words(&[
                ("0", "Auto"),
                ("1", "25 ms"),
                ("2", "60 ms"),
                ("3", "125 ms"),
            ]),
            "0",
        );
    }
}

/// Sound: the same keys in both versions. `eq`'s default is what a first start has.
fn sound(l: &mut List, v: Ver) {
    let v5 = v == Ver::V5;
    let gain = |names: &[&str], lo: i8, hi: i8| Kind::Bands {
        names: names.iter().map(|n| n.to_string()).collect(),
        lo: lo.into(),
        hi: hi.into(),
        step: 2,
    };
    l.at("Sound", "Equalizers");
    let hz = data::EQ_BANDS.map(|b| format!("{b} Hz"));
    let hz: Vec<&str> = hz.iter().map(String::as_str).collect();
    let flat = [0i8; 10];
    let start = if v5 { flat } else { data::EQ_PRESETS[3].1 };
    l.bands(
        "eq",
        "Equalizer",
        "Ten bands",
        gain(&hz, -eq::BAND_MAX, eq::BAND_MAX),
        joined(&start),
    );
    l.bit("adv", 4, "Tone control", "In place of the ten bands");
    l.bands(
        "tone",
        "Tone bands",
        "With Tone control on",
        gain(&["Bass", "Middle", "Treble"], -eq::BAND_MAX, eq::BAND_MAX),
        joined(&[0; 3]),
    );
    l.pick(
        "jack_eq",
        "On the headphone jack",
        "Which equalizer the jack plays through. Bluetooth always has the ten bands",
        words(&[("dac", "DAC EQ"), ("10band", "Ten bands")]),
        // Without the line both versions go by the ten bands: flat, and the DAC EQ has the jack.
        if v5 { "dac" } else { "10band" },
    );
    l.bands(
        "dac_eq",
        "DAC EQ",
        CURVE_OPTION,
        gain(
            &["Bass", "400", "1.5k", "4k", "Treble"],
            dac_eq::BAND_MIN,
            dac_eq::BAND_MAX,
        ),
        joined(&[0; dac_eq::BANDS]),
    );
    let bass = "Where the player’s sound library has it";
    if v5 {
        let kind = Kind::Slider {
            lo: 0,
            hi: 10,
            step: 1,
        };
        l.put("clear_bass", "Clear Bass", bass, kind, 0);
    } else {
        let steps = counted(advanced::CLEAR_BASS);
        l.pick("clear_bass", "Clear Bass", bass, steps, "0");
    }
    l.put(
        "hpeq",
        "Headphone EQ",
        "An AutoEQ profile in cinder_eq. Needs the installer’s mono and soundscapes option",
        Kind::File(hp_eq::DIR),
        "",
    );
    l.switch("vol_curve_on", "Your own volume curve", CURVE_OPTION, false);
    l.put(
        "vol_curve",
        "Volume curve",
        "How loud each volume is, as the step of Sony’s own curve it plays",
        Kind::Curve,
        joined(&vol_curve::STRAIGHT),
    );

    l.at("Sound", "Effects");
    l.bit("adv", 0, "Source Direct", "Past every effect, as recorded");
    l.bit(
        "sound",
        5,
        "ClearAudio+",
        "Sony’s own setting for everything below",
    );
    l.bit("sound", 0, "DSEE HX", "Restores detail in compressed files");
    l.bit("adv", 3, "DSEE HX custom", "With DSEE HX on");
    l.pick(
        "dsee_mode",
        "DSEE HX custom type",
        "",
        counted(advanced::DSEE_MODES),
        "0",
    );
    l.bit("adv", 2, "DSEE AI", "In place of DSEE HX");
    l.bit("sound", 1, "Vinyl processor", "");
    l.pick(
        "vinyl_type",
        "Vinyl type",
        "",
        counted(advanced::VINYL_TYPES),
        "0",
    );
    l.bit("sound", 2, "VPT surround", "");
    l.pick("vpt_mode", "VPT room", "", counted(nav::VPT_MODES), "0");
    l.bit("sound", 3, "DC Phase Linearizer", "");
    l.pick(
        "dc_type",
        "DC Phase type",
        "",
        counted(nav::DC_PHASE_TYPES),
        "0",
    );
    l.bit("adv", 1, "Clear Phase", "");
    l.switch(
        "crossfeed",
        "Crossfeed",
        "Softens hard left and right. Needs the installer’s mono and soundscapes option",
        false,
    );

    l.at("Sound", "Volume and output");
    l.switch(
        "replaygain",
        "ReplayGain",
        "Evens the volume from the files’ tags. Needs the installer’s mono and soundscapes option",
        false,
    );
    l.switch(
        "replaygain_album",
        "Album gain",
        "Keeps an album’s loud and quiet songs as they are",
        false,
    );
    l.bit("sound", 4, "Normaliser", "Evens the volume, Sony’s way");
    let pan = Kind::Slider {
        lo: 0,
        hi: 100,
        step: 1,
    };
    l.put("balance100", "Balance", "", pan, 50).unit = "balance";
    l.switch("mono", "Mono", "Both ears hear everything", false);
    l.switch(
        "volume_limit",
        "Volume limit",
        "Holds the volume to a level that is safe for long listening",
        false,
    );
    l.switch(
        "dsd_native",
        "Native DSD",
        "Sends DSD files to the jack as they are",
        false,
    );
    let amp = "Uses more battery";
    l.bit("adv", 5, "Linear headphone amplifier", amp);
    if v5 {
        l.pick(
            "profile_follow",
            "Presets also set mono, amplifier and DAC EQ",
            "",
            words(&[("0", "Off"), ("7", "On")]),
            "0",
        );
    } else {
        l.at("Sound", "What a preset also sets");
        for (bit, label) in ["Mono", "Linear headphone amplifier", "DAC EQ"]
            .iter()
            .enumerate()
        {
            l.bit("profile_follow", bit as u8, label, "");
        }
    }

    l.at("Sound", "Noise cancelling");
    l.pick(
        "nc_mode",
        "Mode",
        "Only with Sony’s noise cancelling earphones",
        counted(nc::MODES.map(|m| m.0)),
        "0",
    );
    l.pick(
        "nc_model",
        "Your earphones",
        "The plug cannot say which model it is",
        counted(nc::MODELS.map(|m| m.0)),
        "0",
    );

    l.at("Sound", "Soundscapes");
    l.switch("ambient_on", "Play a soundscape", MONO_OPTION, false);
    l.pick(
        "ambient",
        "Sound",
        "",
        soundscape::SOUNDS
            .iter()
            .map(|s| (s.0.to_string(), s.1.to_string()))
            .collect(),
        &soundscape::DEFAULT_SOUND.to_string(),
    );
    let levels = Kind::Bands {
        names: vec!["On its own".into(), "With music".into()],
        lo: 0,
        hi: 100,
        step: 1,
    };
    let start = [soundscape::DEFAULT_ALONE, soundscape::DEFAULT_MUSIC];
    l.put("ambient_levels", "Levels", "", levels, joined(&start))
        .unit = "%";
}

fn playback(l: &mut List, v: Ver) {
    l.at("Playback", "");
    let (start, d) = match v {
        Ver::V4 => (
            words(&[
                ("library", "Library"),
                ("now_playing", "Now Playing"),
                ("menu", "Menu"),
                ("last", "Last screen"),
            ]),
            "library",
        ),
        Ver::V5 => (
            words(&[
                ("now_playing", "Now Playing"),
                ("library", "Library"),
                ("menu", "Places"),
                ("last", "Last screen"),
            ]),
            "now_playing",
        ),
    };
    l.pick(
        "home_screen",
        "Start on",
        "What the player opens on",
        start,
        d,
    );
    l.pick(
        "shuffle_by",
        "Shuffle",
        "What the Shuffle button mixes",
        shuffle::ShuffleBy::ALL
            .iter()
            .map(|b| (b.token().to_string(), nice(b.token())))
            .collect(),
        "songs",
    );
    if v == Ver::V5 {
        l.switch(
            "v5_park",
            "Keep Up Next on the Shelf",
            "Playing something else sets it aside",
            true,
        );
    }
}

fn library_v4(l: &mut List) {
    l.at("Library", "");
    let views = words(&[("list", "List"), ("compact", "Compact"), ("grid", "Grid")]);
    l.put(
        "lib_views",
        "Layout",
        "A tab that does not have the layout shows the list",
        Kind::Each {
            names: ["Songs", "Albums", "Artists", "Playlists"]
                .map(String::from)
                .into(),
            options: views,
        },
        "list,list,list,list",
    );
    l.switch(
        "folders_tab",
        "Folders tab",
        "Browse the music folders in the Library",
        false,
    );
    shared_library(l);
    l.switch(
        "sensme_follow_time",
        "SensMe follows the time",
        "Opens the channel for the time of day",
        false,
    );
}

fn shared_library(l: &mut List) {
    l.switch(
        "ignore_the",
        "Ignore “The” when sorting",
        "The Beatles under B",
        false,
    );
    l.switch(
        "delete_music",
        "Delete music from the player",
        "Adds Delete to Song info and Album info",
        false,
    );
}

fn library_v5(l: &mut List) {
    l.at("Library", "");
    let mut views = words(&[("list", "List"), ("compact", "Compact")]);
    views.extend((1..=5).map(|n| (format!("grid{n}"), format!("Grid, {n} across"))));
    l.put(
        "v5_layout",
        "Layout",
        "Folders has no covers, so a grid leaves it a list",
        Kind::Each {
            names: View::ALL.map(|v| v.name().to_string()).into(),
            options: views,
        },
        "list,grid3,list,list,list,list,list,list",
    )
    .also = "lib_views";
    l.pick(
        "v5_row_swipe",
        "Swipe a row",
        "Right adds to Up Next, left plays it next. Swapped turns them round",
        words(&[
            ("right", "Right adds"),
            ("swapped", "Swapped"),
            ("off", "Off"),
        ]),
        "right",
    );
    l.switch(
        "v5_bars",
        "Moving bars",
        "Animate the playing song’s bars",
        true,
    );
    l.switch(
        "v5_folders",
        "Folders",
        "Browse the music folders as a Library view",
        true,
    );
    l.pick(
        "v5_book_folders",
        "Audiobooks in Folders",
        "Audiobooks keep your place; music follows Shuffle and Repeat",
        words(&[
            ("off", "Off"),
            ("book", "Play as audiobooks"),
            ("music", "Play as music"),
        ]),
        "book",
    );
    shared_library(l);
    l.at("Moods", "");
    l.switch("v5_moods", "Moods", "Show moods and similar songs", true);
    l.pick(
        "v5_mood_tap",
        "Tap a mood",
        "",
        words(&[("list", "Show songs"), ("shuffle", "Shuffle")]),
        "list",
    );

    l.at("Controls", "");
    l.put(
        "v5_toolbar",
        "Now Playing toolbar",
        "Two to five buttons. Empty: the theme’s own",
        Kind::Tools(
            Tool::ALL
                .iter()
                .map(|t| (t.token().to_string(), t.label().to_string()))
                .collect(),
        ),
        "",
    );
    l.pick(
        "np_swipe_up",
        "Swipe up on Now Playing",
        "",
        words(&[
            ("shelf", "Shelf"),
            ("upnext", "Up Next"),
            ("library", "Library"),
            ("menu", "Places"),
            ("sound", "Sound"),
            ("eq", "Equalizer"),
            ("bluetooth", "Bluetooth"),
            ("folders", "Folders"),
        ]),
        "shelf",
    );
    l.pick(
        "np_swipe_down",
        "Swipe down on Now Playing",
        "",
        words(&[
            ("off", "Off"),
            ("menu", "Places"),
            ("library", "Library"),
            ("upnext", "Up Next"),
            ("sound", "Sound"),
            ("eq", "Equalizer"),
            ("bluetooth", "Bluetooth"),
            ("folders", "Folders"),
        ]),
        "off",
    );
    l.switch(
        "v5_quick",
        "Pull-down panel",
        "Pull down from the top: brightness, Night, sleep, Bluetooth, Wi-Fi",
        true,
    );
    l.switch(
        "hold_buttons",
        "Hold also locks the side buttons",
        "",
        false,
    );
}

fn power(l: &mut List, v: Ver) {
    let v4 = v == Ver::V4;
    l.at("Power", "");
    l.pick(
        "screen_off",
        "Screen off after",
        "",
        words(&SCREEN_OFF),
        "30",
    );
    l.pick(
        "auto_off",
        "Turn off when idle",
        "With nothing playing",
        words(&AUTO_OFF),
        if v4 { "30" } else { "0" },
    );
    l.switch(
        "bt_idle_off",
        "Bluetooth off when idle",
        "After ten minutes with the screen off and nothing playing",
        v4,
    );
    l.at("Power", "Alarm");
    l.switch(
        "alarm",
        "Alarm",
        if v4 {
            "Wakes the player, even from sleep, and plays what was playing"
        } else {
            "Wakes the player, even from sleep, and plays music or a sound"
        },
        false,
    );
    l.put("alarm_at", "Alarm time", "", Kind::Time, "07:00");
    if !v4 {
        let plays = [("0", "Last song"), ("1", "Liked"), ("2", "A sound")];
        l.pick("v5_alarm_play", "Play", "", words(&plays), "0");
        let level = Kind::Slider {
            lo: 0,
            hi: 120,
            step: 1,
        };
        l.put("v5_alarm_vol", "Volume", "", level, 40);
    }
}

fn bluetooth(l: &mut List, v: Ver) {
    l.at("Bluetooth", "");
    l.switch("bt_on", "Bluetooth", "Takes effect at the next start", true);
    // The order the page has them in, with every component there.
    let codecs = bluetooth::choices(true, true)
        .iter()
        .map(|&c| (c.to_string(), bluetooth::codec_name(c, true).to_string()))
        .collect();
    l.pick(
        "bt_codec",
        "Codec",
        "AAC and SBC XQ need their installer options",
        codecs,
        "0",
    );
    l.pick(
        "bt_ldac_quality",
        "LDAC quality",
        "kbps. Auto follows the signal",
        counted(["Auto", "990", "660", "330"]),
        "0",
    );
    l.switch(
        "bt_enhanced",
        "Use Enhanced Mode",
        "The buttons set the headphones’ own level",
        true,
    );
    l.pick(
        "bt_fine",
        "Fine volume",
        "Splits one press of the headphones’ own steps into half decibels",
        counted(["Off", "1 dB", "2 dB", "3 dB"]),
        "0",
    );
    let rx = match v {
        Ver::V4 => ["Auto", "LDAC or SBC", "AAC or SBC", "SBC only"],
        Ver::V5 => ["Auto", "LDAC", "AAC", "SBC"],
    };
    l.pick(
        "rx_codec",
        "Receiver codec",
        "When a phone plays to the player",
        counted(rx),
        "0",
    );
}

fn wifi(l: &mut List, v: Ver) {
    l.at("Wi-Fi", "");
    l.switch(
        "wifi_autostart",
        "Join at start",
        "Turns Wi-Fi on and joins when the player starts",
        false,
    );
    l.switch(
        "wifi_clock",
        "Set the clock from the internet",
        "Keeps your time zone",
        false,
    );
    l.switch(
        "wifi_lb",
        "Send plays",
        "ListenBrainz or Last.fm. Needs a token or a sign-in on the player first",
        false,
    );
    l.switch(
        "wifi_updates",
        "Check for updates",
        "Says when a new Cinder is out",
        false,
    );
    l.switch(
        "wifi_airplay",
        "AirPlay",
        "Phones and computers can send music here. Wi-Fi stays on",
        false,
    );
    if v == Ver::V4 {
        for (key, label, help) in [
            (
                "wifi_lyrics",
                "Fetch missing lyrics",
                "From LRCLIB, saved beside the song",
            ),
            (
                "wifi_art",
                "Fetch missing album art",
                "From MusicBrainz, saved as cover.jpg",
            ),
            (
                "wifi_play_to",
                "Play to this player",
                "Phones and PCs send music here",
            ),
            (
                "wifi_remote",
                "Phone remote",
                "Play and send music from a phone",
            ),
            (
                "wifi_drive",
                "Share the drive",
                "Map it on a computer, or sync with Flint",
            ),
        ] {
            l.switch(key, label, help, false);
        }
    }
}

// ── settings.json ─────────────────────────────────────────────────────────────────────────────

fn pairs(all: &[(String, String)]) -> String {
    let all: Vec<String> = all
        .iter()
        .map(|(v, w)| format!("[{},{}]", json_str(v), json_str(w)))
        .collect();
    format!("\"options\":[{}]", all.join(","))
}

fn strs(all: &[String]) -> String {
    let all: Vec<String> = all.iter().map(|s| json_str(s)).collect();
    format!("\"names\":[{}]", all.join(","))
}

impl Kind {
    /// The kind's word, and the fields that go with it.
    fn json(&self) -> String {
        let (word, rest) = match self {
            Kind::Switch => ("switch", String::new()),
            Kind::Bit(b) => ("bit", format!("\"bit\":{b}")),
            Kind::Choice(o) => ("choice", pairs(o)),
            Kind::Slider { lo, hi, step } => {
                ("slider", format!("\"lo\":{lo},\"hi\":{hi},\"step\":{step}"))
            }
            Kind::Bands {
                names,
                lo,
                hi,
                step,
            } => (
                "bands",
                format!("{},\"lo\":{lo},\"hi\":{hi},\"step\":{step}", strs(names)),
            ),
            Kind::Curve => {
                let names = vol_curve::STRAIGHT.map(|p| p.to_string());
                let hi = vol_curve::MAX;
                (
                    "curve",
                    format!("{},\"lo\":0,\"hi\":{hi},\"step\":1", strs(&names)),
                )
            }
            Kind::Each { names, options } => {
                ("each", format!("{},{}", strs(names), pairs(options)))
            }
            Kind::Tools(o) => ("tools", pairs(o)),
            Kind::Time => ("time", String::new()),
            Kind::Minutes => ("minutes", String::new()),
            Kind::Theme(empty) => ("theme", format!("\"empty\":{empty}")),
            Kind::Colours => ("colours", String::new()),
            Kind::Colour => ("colour", String::new()),
            Kind::Palette => ("palette", String::new()),
            Kind::File(dir) => ("file", format!("\"dir\":{}", json_str(dir))),
        };
        let comma = if rest.is_empty() { "" } else { "," };
        format!("\"kind\":\"{word}\"{comma}{rest}")
    }
}

pub fn json() -> String {
    let one = |s: &Setting| {
        let mut more = String::new();
        for (name, v) in [("help", s.help), ("unit", s.unit), ("also", s.also)] {
            if !v.is_empty() {
                more.push_str(&format!(",\"{name}\":{}", json_str(v)));
            }
        }
        format!(
            "{{\"key\":{},\"page\":{},\"group\":{},\"label\":{},{},\"default\":{}{more}}}",
            json_str(&s.key),
            json_str(s.page),
            json_str(s.group),
            json_str(&s.label),
            s.kind.json(),
            json_str(&s.default),
        )
    };
    let all = |v| list(v).iter().map(one).collect::<Vec<_>>().join(",\n");
    format!(
        "{{\"v4\":[\n{}],\n\"v5\":[\n{}]}}\n",
        all(Ver::V4),
        all(Ver::V5)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_setting_is_listed_once_and_its_default_is_a_value_it_takes() {
        for v in [Ver::V4, Ver::V5] {
            let mut seen = HashSet::new();
            for s in list(v) {
                let bit = match s.kind {
                    Kind::Bit(b) => b as i32,
                    _ => -1,
                };
                assert!(seen.insert((s.key.clone(), bit)), "{v:?} {} twice", s.key);
                assert!(!s.page.is_empty() && !s.label.is_empty(), "{}", s.key);
                assert!(v == Ver::V5 || !s.key.starts_with("v5_"), "{}", s.key);
                match &s.kind {
                    Kind::Choice(o) => {
                        assert!(
                            o.iter().any(|o| o.0 == s.default),
                            "{}: {}",
                            s.key,
                            s.default
                        )
                    }
                    Kind::Bands { names, .. } | Kind::Each { names, .. } => {
                        assert_eq!(s.default.split(',').count(), names.len(), "{}", s.key)
                    }
                    _ => {}
                }
            }
            assert!(seen.len() > 60, "{v:?}: {}", seen.len());
        }
    }
}
