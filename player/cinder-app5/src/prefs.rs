//! What each settings page holds (`cinder-ui/src/set5.rs` draws them) and what a tap on it does.
//! A row is here once its setting works; the rest of the feature map's rows come with the screens
//! they change.

use crate::backend::Snapshot;
use crate::clock::Which;
use crate::settings;
use crate::viz as V;
use cinder_ui::accent5;
use cinder_ui::i18n::{text, Language};
use cinder_ui::lib5::n_songs;
use cinder_ui::np5::Tool;
use cinder_ui::parts5::Chip;
use cinder_ui::set5::{Glyph, Kind, Row};
use cinder_ui::song_lists::group_thousands;
use cinder_ui::step5::Step;
use cinder_ui::theme::Accent;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    All,
    Look,
    Playback,
    Library,
    /// Look ▸ Library and its Lists (`lib_prefs.rs`).
    LibLayout,
    LibLists,
    Moods,
    Controls,
    Power,
    /// Clock and alarm (`clock.rs`).
    Clock,
    System,
    About,
    /// About ▸ Licences (`about.rs`).
    Licences,
    Device,
    /// System ▸ Storage, and System ▸ Language.
    Storage,
    Language,
    /// The pull-down panel, and the menu a long Power press opens.
    Quick,
    Power2,
    /// Look ▸ Theme and Look ▸ Colours.
    Themes,
    ThemesNight,
    /// Colours ▸ the last dot: every colour (`cinder_ui::accent5`).
    Accent,
    Colours,
    /// Look ▸ Theme ▸ Adjust, for the day's theme or Night's (`adjust.rs`).
    Adjust,
    AdjustNight,
    /// Library ▸ Database: how many songs, and the rebuild.
    Database,
    /// Look ▸ Visualiser (`viz.rs`).
    Viz,
    /// System ▸ Updates (`updates.rs`).
    Updates,
    /// The first start's page (`welcome_rows`), and Places ▸ Help.
    Welcome,
    Help,
}

/// What a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Sec,
    Open(Group),
    /// The root's Sound row: the Sound screen itself.
    OpenSound,
    Size,
    /// A key that is 0 or 1, its default, and the shell's action (0: none).
    Flag(&'static str, bool, i32),
    /// A key that holds one of these values, shown by these words.
    Choice(
        &'static str,
        &'static [(&'static str, &'static str)],
        usize,
        i32,
    ),
    /// A key that holds 1..=n.
    Steps(&'static str, usize, usize, i32),
    Theme,
    /// Night on or off, from the panel.
    Night,
    Sleep,
    Accent,
    Tools,
    /// The toolbar's buttons as tiles; a tap opens what that one can do (`Sheet::Tool`).
    Slots,
    /// The hour and minute of the clock being set, or of the alarm.
    Time(crate::clock::Which),
    /// What the alarm plays, three tiles; its volume; the line under them.
    AlarmPlay,
    AlarmVol,
    AlarmNote,
    /// Hands the shell an action; asks first when `true`.
    Do(i32, bool),
    Version,
    Songs,
    /// How many installer options are on; no row when that cannot be read.
    Options,
    /// The firmware Cinder is installed over.
    Base,
    /// The charge, and whether the cable is in.
    Battery,
    /// The installed languages, one chosen (`language`).
    Lang,
    /// Tile `k` of the themes (then the refused ones), of the colours.
    ThemeTile,
    /// A Winamp skin or tape from the drive for the theme (`art_choice`); the first is its own.
    ArtTile,
    /// Theme at night: the first tile is the day's theme.
    NightTile,
    ColourTile,
    /// A colour of the Accent page.
    AccentTile,
    /// Power's menu: back to Cinder's theme.
    UseCinder,
    /// An Adjust row: a switch, or (None) back to the theme's own; on Night's theme when `true`.
    Adjust(Option<crate::adjust::Key>, bool),
    /// Look ▸ Visualiser ▸ Choose a style: the chooser sheet.
    VizStyle,
    /// The Wi-Fi switch (only where Wi-Fi is installed).
    WifiSwitch,
    /// Clock and alarm ▸ Set from the internet (only where Wi-Fi is installed).
    NetClock,
    /// The time zone, between − and +.
    Zone,
    /// The Updates button: check, install or try again.
    Update,
    /// Says how something is done; a tap does nothing.
    Tip,
    /// Big or Huge, as tiles on the welcome page (the Size sheet's choice).
    SizePick,
    /// The welcome page's Start: Now Playing.
    Start,
    /// Look ▸ Library: the layouts, a list to show or hide, and the theme's own again.
    LibLayout,
    LibList(cinder_ui::lib5::View),
    LibReset,
}

use What::*;

const ACT_BATTERY_CARE: i32 = 13;
pub const ACT_BRIGHTNESS: i32 = 20;
const ACT_SCREEN_OFF: i32 = 21;
const ACT_BOOT_STOCK: i32 = 22;
const ACT_RESTART: i32 = 24;
const ACT_POWER_OFF: i32 = 25;
const ACT_BT_TOGGLE: i32 = 26;
pub const ACT_RESCAN: i32 = 45;
/// Re-applies the whole sound and screen chain from the settings (cinder.h `SETTINGS_RESET`).
pub const ACT_SETTINGS_RESET: i32 = 37;

/// The buttons the toolbar can hold so far.
/// The fewest and the most buttons the toolbar holds.
const BUTTONS: (usize, usize) = (2, 5);

pub const TOOLS: [Tool; 9] = [
    Tool::Library,
    Tool::UpNext,
    Tool::Places,
    Tool::Bluetooth,
    Tool::Sound,
    Tool::Settings,
    Tool::Lyrics,
    Tool::Sleep,
    Tool::Shelf,
];

type Line = (&'static str, &'static str, What);

pub(crate) fn lines(g: Group) -> &'static [Line] {
    match g {
        Group::All => &[
            ("Size", "Text, rows and buttons", Size),
            ("Look", "Brightness, theme, colours", Open(Group::Look)),
            ("Sound", "Equalizers, effects, output", OpenSound),
            ("Playback", "Start screen, the Shelf", Open(Group::Playback)),
            ("Library", "Folders, sorting, rebuild", Open(Group::Library)),
            ("Moods", "Mixes and similar songs", Open(Group::Moods)),
            (
                "Controls",
                "Toolbar, pull-down, Hold",
                Open(Group::Controls),
            ),
            (
                "Power",
                "Battery care, screen off, idle",
                Open(Group::Power),
            ),
            ("Clock and alarm", "", Open(Group::Clock)),
            ("System", "Device, about, restart", Open(Group::System)),
        ],
        Group::Look => &[
            ("Brightness", "", Steps("brightness", 5, 3, ACT_BRIGHTNESS)),
            ("Theme", "Layout, type and shapes", Open(Group::Themes)),
            ("Colours", "Palette and accent", Open(Group::Colours)),
            ("Library", "Layout and lists", Open(Group::LibLayout)),
            ("Day or night", "Auto turns Night on by the clock", Theme),
            (
                "Night starts",
                "For Auto",
                Choice(
                    "night_from",
                    &[
                        ("1200", "20:00"),
                        ("1260", "21:00"),
                        ("1320", "22:00"),
                        ("1380", "23:00"),
                    ],
                    2,
                    super::ui::ACT_THEME,
                ),
            ),
            (
                "Night ends",
                "For Auto",
                Choice(
                    "night_until",
                    &[("360", "06:00"), ("420", "07:00"), ("480", "08:00")],
                    1,
                    super::ui::ACT_THEME,
                ),
            ),
            (
                "Theme at night",
                "Changes with Night, and back",
                Open(Group::ThemesNight),
            ),
            (
                "Visualiser",
                "Tap the cover to show it, hold to choose",
                Open(Group::Viz),
            ),
            (
                "Top bar",
                "Clock, battery, Places and the Shelf above every screen",
                Flag("v5_top_bar", false, 0),
            ),
            (
                "Edge bar",
                "Letters to jump by, a scroll bar, or nothing at the list’s right edge",
                Choice(
                    "v5_edge",
                    &[("az", "A–Z"), ("bar", "Scroll bar"), ("off", "Off")],
                    0,
                    0,
                ),
            ),
        ],
        Group::Viz => &[
            (
                "Choose a style",
                "13 styles. Holding the cover opens this too",
                VizStyle,
            ),
            (
                "Over the cover",
                "The cover stays, dimmed, behind it",
                Flag("v5_viz_over", false, 0),
            ),
            ("Peak markers", "", Flag("viz_peaks", false, 0)),
            (
                "Response",
                "",
                Choice("viz_response", V::RESPONSE, V::RESPONSE_D, 0),
            ),
            ("Bands", "", Choice("viz_bands", V::BANDS, V::BANDS_D, 0)),
            (
                "Level scale",
                "",
                Choice("viz_scale", V::SCALE, V::SCALE_D, 0),
            ),
            ("Range", "", Choice("viz_range", V::RANGE, V::RANGE_D, 0)),
            (
                "Frame rate",
                "Times a second. More costs more battery",
                Choice("viz_rate", V::RATE, V::RATE_D, 0),
            ),
        ],
        Group::Playback => &[
            (
                "Start on",
                "What the player opens on",
                Choice(
                    "home_screen",
                    &[
                        ("now_playing", "Now Playing"),
                        ("library", "Library"),
                        ("menu", "Places"),
                        ("last", "Last screen"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Shuffle",
                "What the Shuffle button mixes",
                Choice(
                    "shuffle_by",
                    &[
                        ("songs", "Songs"),
                        ("albums", "Albums"),
                        ("artists", "Artists"),
                        ("spread", "Spread"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Keep Up Next on the Shelf",
                "Playing something else sets it aside",
                Flag("v5_park", true, 0),
            ),
        ],
        Group::Moods => &[
            (
                "Moods",
                "Show moods and similar songs",
                Flag("v5_moods", true, 0),
            ),
            (
                "Tap a mood",
                "",
                Choice(
                    "v5_mood_tap",
                    &[("list", "Show songs"), ("shuffle", "Shuffle")],
                    0,
                    0,
                ),
            ),
            ("Analysis", "", Tip),
            (
                "Flint",
                "Analyse your music on the computer and send Moods over USB.",
                Tip,
            ),
        ],
        Group::Library => &[
            ("Database", "", Open(Group::Database)),
            (
                "Swipe a row",
                "Right adds to Up Next, left plays it next. Swapped turns them round",
                Choice(
                    "v5_row_swipe",
                    &[
                        ("right", "Right adds"),
                        ("swapped", "Swapped"),
                        ("off", "Off"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Moving bars",
                "Animate the playing song’s bars",
                Flag("v5_bars", true, 0),
            ),
            (
                "Folders",
                "Browse the music folders as a Library view",
                Flag("v5_folders", true, 0),
            ),
            (
                "Audiobooks in Folders",
                "Audiobooks keep your place; music follows Shuffle and Repeat",
                Choice(crate::books::FOLDERS_KEY, crate::books::FOLDERS, 0, 0),
            ),
            (
                "Ignore “The” when sorting",
                "The Beatles under B",
                Flag("ignore_the", false, 0),
            ),
            (
                "Delete music from the player",
                "Adds Delete to Song info and Album info",
                Flag("delete_music", false, 0),
            ),
        ],
        Group::Controls => &[
            ("NOW PLAYING TOOLBAR", "", Sec),
            ("", "", Slots),
            ("Buttons", "", Tools),
            ("TOUCH AND BUTTONS", "", Sec),
            (
                "Swipe up on Now Playing",
                "",
                Choice(
                    "np_swipe_up",
                    &[
                        ("shelf", "Shelf"),
                        ("upnext", "Up Next"),
                        ("library", "Library"),
                        ("menu", "Places"),
                        ("sound", "Sound"),
                        ("eq", "Equalizer"),
                        ("bluetooth", "Bluetooth"),
                        ("folders", "Folders"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Swipe down on Now Playing",
                "",
                Choice(
                    "np_swipe_down",
                    &[
                        ("off", "Off"),
                        ("menu", "Places"),
                        ("library", "Library"),
                        ("upnext", "Up Next"),
                        ("sound", "Sound"),
                        ("eq", "Equalizer"),
                        ("bluetooth", "Bluetooth"),
                        ("folders", "Folders"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Pull-down panel",
                "Pull down from the top: brightness, Night, sleep, Bluetooth, Wi-Fi",
                Flag("v5_quick", true, 0),
            ),
            (
                "Hold also locks the side buttons",
                "",
                Flag("hold_buttons", false, 0),
            ),
        ],
        Group::Power => &[
            ("Battery", "", Battery),
            (
                "Battery care",
                "Stops charging at 90 %, so the battery ages slower",
                Flag("battery_care_now", false, ACT_BATTERY_CARE),
            ),
            (
                "Screen off after",
                "",
                Choice(
                    "screen_off",
                    &[
                        ("0", "Never"),
                        ("15", "15 s"),
                        ("30", "30 s"),
                        ("60", "1 min"),
                        ("120", "2 min"),
                    ],
                    2,
                    ACT_SCREEN_OFF,
                ),
            ),
            (
                "Turn off when idle",
                "With nothing playing",
                Choice(
                    "auto_off",
                    &[
                        ("0", "Never"),
                        ("15", "15 min"),
                        ("30", "30 min"),
                        ("60", "1 h"),
                    ],
                    0,
                    0,
                ),
            ),
            (
                "Bluetooth off when idle",
                "After ten minutes with the screen off and nothing playing",
                Flag("bt_idle_off", false, 0),
            ),
        ],
        Group::Clock => &[
            ("CLOCK", "", Sec),
            ("", "", Time(Which::Clock)),
            ("Set the clock", "", Do(crate::clock::ACT_CLOCK_SET, false)),
            ("Time zone", "", Zone),
            ("Set from the internet", "", NetClock),
            ("ALARM", "", Sec),
            (
                "Alarm",
                "Wakes the player, even from sleep, and plays music or a sound",
                Flag("alarm", false, 0),
            ),
            ("", "", Time(Which::Alarm)),
            ("Play", "", AlarmPlay),
            ("Volume", "", AlarmVol),
            ("", "", AlarmNote),
        ],
        Group::System => &[
            ("Language", "", Open(Group::Language)),
            (
                "Storage",
                "Free space on the player and the card",
                Open(Group::Storage),
            ),
            ("Updates", "", Open(Group::Updates)),
            (
                "Device",
                "Battery, temperatures, storage",
                Open(Group::Device),
            ),
            ("About", "", Open(Group::About)),
            ("Restart", "", Do(ACT_RESTART, true)),
            ("Power off", "", Do(ACT_POWER_OFF, true)),
            (
                "Boot to stock",
                "Restarts into Sony’s player once",
                Do(ACT_BOOT_STOCK, true),
            ),
            (
                "Reset settings",
                "Keeps the library, what is playing and the Shelf",
                Do(ACT_SETTINGS_RESET, true),
            ),
        ],
        Group::Language => &[("Language", "", Lang)],
        Group::Quick => &[
            ("Brightness", "", Steps("brightness", 5, 3, ACT_BRIGHTNESS)),
            ("Night", "", Night),
            ("Sleep timer", "", Sleep),
            ("Bluetooth", "", Flag("bt_on", true, ACT_BT_TOGGLE)),
            ("Wi-Fi", "", WifiSwitch),
        ],
        Group::Power2 => &[
            ("Use Cinder’s theme", "", UseCinder),
            ("Power off", "", Do(ACT_POWER_OFF, false)),
            ("Restart", "", Do(ACT_RESTART, false)),
            ("Screen off", "", Do(crate::ui::ACT_SLEEP, false)),
        ],
        Group::About => &[
            ("Cinder", "", Version),
            ("Installed on", "", Base),
            ("Songs", "", Songs),
            ("Options installed", "", Options),
            ("Licences", "", Open(Group::Licences)),
            (
                "Save a bug report",
                "Logs, to the drive root",
                Do(crate::about::ACT_REPORT, false),
            ),
        ],
        // Shown once (`v5_intro`); Places ▸ Help ▸ First start opens it again.
        Group::Welcome => &[
            ("Size", "Change it any time in Settings", SizePick),
            ("Day or night", "", Theme),
            ("FOUR THINGS TO KNOW", "", Sec),
            ("Back", "Swipe in from the left edge", Tip),
            ("Now Playing", "Tap the clock", Tip),
            ("Shelf", "Swipe up: what you set aside, and your pins", Tip),
            ("Quick panel", "Pull down from the top", Tip),
            ("Start", "", Start),
        ],
        Group::Help => &[
            // First: it is what someone opens Help for when something is wrong (RECOVERY.md).
            ("THE WAY BACK TO SONY", "", Sec),
            (
                "Switch on with the cable in",
                "Not on the first start after an install",
                Tip,
            ),
            (
                "Press Power while the Sony logo shows",
                "Once or twice, no PC needed",
                Tip,
            ),
            (
                "Four failed starts in a row",
                "Cinder hands over by itself",
                Tip,
            ),
            ("Boot to stock, in Settings", "For one start", Tip),
            ("Back to Cinder 0.4", "Run the 0.4 installer on a PC", Tip),
            ("GETTING AROUND", "", Sec),
            ("Back", "Swipe in from the left edge", Tip),
            ("Now Playing", "Tap the clock, or the bar at the foot", Tip),
            ("Shelf", "Swipe up on Now Playing", Tip),
            ("Quick panel", "Pull down from the top edge", Tip),
            (
                "Queue a song",
                "Swipe its row right for Up Next, left to play it next",
                Tip,
            ),
            (
                "Visualiser",
                "Tap the cover; swipe for the next style, hold to choose",
                Tip,
            ),
            (
                "First start",
                "The welcome page again",
                Open(Group::Welcome),
            ),
        ],
        Group::Licences
        | Group::Device
        | Group::Storage
        | Group::Themes
        | Group::ThemesNight
        | Group::Colours
        | Group::Accent
        | Group::Adjust
        | Group::AdjustNight
        | Group::Updates
        | Group::LibLayout
        | Group::LibLists
        | Group::Database => &[],
    }
}

pub fn title(g: Group) -> &'static str {
    text(match g {
        Group::All => "Settings",
        Group::Look => "Look",
        Group::Playback => "Playback",
        Group::Library | Group::LibLayout => "Library",
        Group::LibLists => "Lists",
        Group::Moods => "Mood settings",
        Group::Controls => "Controls",
        Group::Power => "Power",
        Group::Clock => "Clock and alarm",
        Group::System => "System",
        Group::About => "About",
        Group::Licences => "Licences",
        Group::Device => "Device",
        Group::Storage => "Storage",
        Group::Language => "Language",
        Group::Quick => "Quick panel",
        Group::Power2 => "Power",
        Group::Themes => "Theme",
        Group::ThemesNight => "Theme at night",
        Group::Colours => "Colours",
        Group::Accent => "Accent",
        Group::Adjust | Group::AdjustNight => "Adjust",
        Group::Database => "Database",
        Group::Viz => "Visualiser",
        Group::Updates => crate::updates::title(),
        Group::Welcome => "Welcome",
        Group::Help => "Help",
    })
}

/// The languages the installer put on the player; English when it names none. Read once: only a
/// reinstall changes it.
pub fn installed() -> &'static [Language] {
    static L: std::sync::OnceLock<Vec<Language>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let mut all = cinder_ui::i18n::installed(cinder_ui::i18n::INSTALLED_PATH);
        // By number, not by a search of `ALL`: that search was unrolled into the sort once per language.
        all.sort_by_key(|l| *l as u8);
        if all.is_empty() {
            all.push(Language::English);
        }
        all
    })
}

/// The language chosen (`language`, v0.4's key and tags), if it is installed; else the first
/// installed.
pub fn language() -> Language {
    let want = Language::from_token(&settings::get("language").unwrap_or_default());
    let all = installed();
    if all.contains(&want) {
        want
    } else {
        all[0]
    }
}

/// The theme in force: the one on trial, else Night's in Night, else the day's.
pub fn theme_id() -> String {
    settings::get("v5_theme_trial")
        .filter(|t| !t.is_empty())
        .or_else(|| night_theme_id().filter(|_| settings::night()))
        .unwrap_or_else(day_theme_id)
}

/// The theme kept; else v0.4's Now Playing style, all of them themes now, read and never written;
/// else Cinder's. (Cassette and Winamp are the bundle's: without it, `Looks` has Cinder's for them.)
pub fn day_theme_id() -> String {
    settings::get("v5_theme")
        .filter(|t| !t.is_empty())
        .or_else(|| {
            let style = settings::get("style")?;
            let id = match style.as_str() {
                "nocturne" | "terminal" | "clock" => &style,
                "cassette" => "cassette-clear",
                "winamp" => "winamp-ember",
                _ => return None,
            };
            Some(id.to_string())
        })
        .unwrap_or_else(|| cinder_ui::palette::BUILTIN_ID.to_string())
}

/// Night's own theme. None: the day's.
pub fn night_theme_id() -> Option<String> {
    settings::get("v5_theme_night").filter(|t| !t.is_empty())
}

/// The colours chosen: `own`, or a palette's id. Unset, the palette v0.4 used (its "cinder" is
/// its default, so it means the theme's own).
pub fn colours_id() -> String {
    let v5 = settings::get("v5_colours").filter(|c| !c.is_empty());
    let v4 = || settings::get("palette").filter(|p| !p.is_empty() && p != "cinder");
    v5.or_else(v4).unwrap_or_else(|| "own".into())
}

/// The theme and colours in force, wearing the listener's accent where they leave it to them.
pub fn chosen(s: &Snapshot) -> crate::looks::Chosen {
    let mut c = crate::looks::resolve(&s.looks, &theme_id(), &colours_id());
    let own = c.tokens.accent.is_some();
    match own_accent() {
        _ if own && !over_theirs() => {}
        Some(mine) => c.tokens = accent5::wear(&c.tokens, mine),
        None if own => c.tokens = accent5::wear(&c.tokens, accent().tokens(false).acc),
        None => {}
    }
    // After the accent: a theme's pieces must be readable in the listener's too.
    cinder_ui::look::skin::readable_for(&mut c.look, &c.tokens);
    c
}

/// The colour picked on the Accent page (`v5_accent = #1a2b3c`); none while one of the six dots is on.
fn own_accent() -> Option<u32> {
    let v = settings::get("v5_accent")?;
    u32::from_str_radix(v.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()
}

/// Whether the listener's accent also replaces the one a palette brings.
fn over_theirs() -> bool {
    settings::flag("v5_accent_over", false)
}

/// Colour `k` of the Accent page, as `v5_accent` holds it.
pub fn accent_at(s: &Snapshot, k: usize) -> Option<String> {
    let c = *accent5::grid(&chosen(s).tokens).get(k)?;
    Some(format!("#{c:06x}"))
}

/// A theme's name, Cinder's where it is not there (that is what it draws as).
fn theme_name(s: &Snapshot, id: &str) -> String {
    s.looks.theme(id).cloned().unwrap_or_default().name
}

const OVER: [(&str, &str); 2] = [("0", "Keep its own"), ("1", "Use mine")];
const THEMES_SITE: &str =
    "To change every colour, the letters, the shapes and where things sit, use Cinder Themes in a \
     computer’s browser: superwilso.github.io/cinder-themes";

/// Colours ▸ Accent: what an accent colours, and every colour that reads on this background.
fn accent_rows(s: &Snapshot) -> (Vec<Row>, Vec<What>) {
    let c = chosen(s);
    let grid = accent5::grid(&c.tokens);
    let sel = own_accent().and_then(|mine| grid.iter().position(|&g| g == mine));
    // As they will look now: at night, the night's version.
    let shown = |&g: &u32| {
        let t = accent5::wear(&c.tokens, g);
        settings::night_dim(t.theme(settings::night(), accent())).acc
    };
    let row = Row {
        label: text("Your accent").to_string(),
        sub: text("Songs, buttons, switches and bars").to_string(),
        kind: Kind::Accents(grid.iter().map(shown).collect(), sel),
    };
    (vec![row], vec![What::AccentTile])
}

/// Under a theme that can wear a Winamp skin or a cassette from the drive: those there are, and where
/// more go. Only while the theme is in force, which is when the drive has been looked at.
fn art_rows(s: &Snapshot, id: &str) -> Vec<(Row, What)> {
    let Some(want) = crate::art_choice::wanted(s).filter(|_| theme_id() == id) else {
        return Vec::new();
    };
    let (names, worn) = crate::art_choice::names();
    let row = |label: &str, kind| Row {
        label: label.to_string(),
        sub: String::new(),
        kind,
    };
    let (title, how) = if want.is_wsz() {
        (
            text("Winamp skin"),
            text("To wear a Winamp skin, copy its .wsz file to the player, not into a folder."),
        )
    } else {
        (
            text("Cassette"),
            text(
                "To play your own cassette, copy its folder to cinder_cassette/tape on the player.",
            ),
        )
    };
    let mut out = Vec::new();
    if !names.is_empty() {
        let first = (None, text("Theme’s own").to_string(), String::new());
        let more = names.into_iter().map(|n| {
            let shown = n
                .rsplit_once('.')
                .filter(|(_, e)| e.eq_ignore_ascii_case("wsz"));
            (
                None,
                shown.map_or(n.clone(), |(stem, _)| stem.to_string()),
                String::new(),
            )
        });
        let tiles = std::iter::once(first).chain(more).collect();
        out.push((row(title, Kind::Sec), Sec));
        out.push((
            row("", Kind::Tiles(tiles, Some(worn.map_or(0, |i| i + 1)))),
            ArtTile,
        ));
    }
    if crate::art_choice::bad() {
        let why = text("The one picked can’t be used, so the theme’s own is shown.");
        out.push((row(why, Kind::Note), Sec));
    }
    out.push((row(how, Kind::Note), Sec));
    out
}

/// A tile's colours from the theme's or palette's `tokens`: by day, or in Night's own on the night
/// page (`nights`).
fn tile_look(tokens: cinder_ui::theme::Tokens, nights: bool) -> cinder_ui::theme::Theme {
    let t = tokens.theme(nights, accent());
    let quiet = settings::night() && !nights;
    let t = if quiet {
        cinder_ui::theme5::at_night(t)
    } else {
        t
    };
    let lit = settings::night_dim(t);
    cinder_ui::theme::Theme {
        // A day tile's background is a colour like any other here: it can be white.
        bg: if quiet {
            lit.scale_color(lit.bg)
        } else {
            lit.bg
        },
        // Not `dim_pct`: the tile's cover block would take the step twice.
        dim_pct: 100,
        ..lit
    }
}

/// Theme `t`'s tile, under its own name.
fn theme_mini(
    l: &crate::looks::Looks,
    t: &cinder_ui::look::DataLook,
    nights: bool,
) -> cinder_ui::theme5::Mini {
    cinder_ui::theme5::Mini {
        name: t.name.clone(),
        look: tile_look(crate::looks::own_tokens(l, t).0, nights),
        play: t.play,
        sizes: t.sizes.clone(),
        crop: t.np[0],
        refused: false,
        count: 1,
    }
}

/// The themes in use: the day's, Night's and the one on trial.
pub fn themes_used() -> Vec<String> {
    [Some(theme_id()), kept_theme(false), kept_theme(true)]
        .into_iter()
        .flatten()
        .collect()
}

/// The theme that is kept for the day's page, or for Night's; none while Night has the day's.
pub fn kept_theme(nights: bool) -> Option<String> {
    if nights {
        night_theme_id()
    } else {
        Some(day_theme_id())
    }
}

/// The sheet of variations over a theme page (`nights`: Night's), for tile `k`: the family's name,
/// its rows, and each of its tiles' theme by its place in the list.
pub fn family_rows(s: &Snapshot, nights: bool, k: usize) -> Option<(String, Vec<Row>, Vec<usize>)> {
    use cinder_ui::look;
    let l = &s.looks;
    let members = look::families(&l.themes).into_iter().nth(k)?;
    let base = &l.themes[members[0]];
    let kept = kept_theme(nights);
    let tiles = members.iter().map(|&i| {
        let t = &l.themes[i];
        cinder_ui::theme5::Mini {
            name: look::short_name(t, base).to_string(),
            ..theme_mini(l, t, nights)
        }
    });
    let sel = (members.iter())
        .position(|&i| Some(&l.themes[i].id) == kept.as_ref())
        .unwrap_or(usize::MAX);
    let row = |label: &str, kind| Row {
        label: label.to_string(),
        sub: String::new(),
        kind,
    };
    let rows = vec![
        row(text("Tap one to try it for 15 seconds."), Kind::Note),
        row("", Kind::Themes(tiles.collect(), sel)),
    ];
    Some((
        look::group_name(&l.themes, &members).to_string(),
        rows,
        members,
    ))
}

/// Look ▸ Theme, Theme at night and Colours: the tiles, what did not load, and where more come from.
fn looks_rows(g: Group, s: &Snapshot) -> (Vec<Row>, Vec<What>) {
    use cinder_ui::theme5::{Mini, Swatch};
    let l = &s.looks;
    // The night page's tiles are in night's colours, every other in the day's.
    let nights = g == Group::ThemesNight;
    let day = |tokens| tile_look(tokens, nights);
    let row = |label: &str, sub: String, kind| Row {
        label: text(label).to_string(),
        sub,
        kind,
    };
    let mut out = Vec::new();
    let mut acts = Vec::new();
    if g != Group::Colours && l.more {
        // They come a moment after the page (`Ui::ask_themes`): no tile to tap that then moves.
        out.push(row("Loading…", String::new(), Kind::Note));
        acts.push(Sec);
    } else if g != Group::Colours {
        // One tile a family (`look::families`): the variation in use, else the theme itself.
        let families = cinder_ui::look::families(&l.themes);
        let at = |id: &str| l.themes.iter().position(|t| t.id == id);
        let family = |i: usize| families.iter().position(|f| f.contains(&i));
        let kept = kept_theme(nights);
        let tile = |f: &Vec<usize>| {
            let used = f.iter().find(|&&i| Some(&l.themes[i].id) == kept.as_ref());
            Mini {
                name: cinder_ui::look::group_name(&l.themes, f).to_string(),
                count: f.len(),
                ..theme_mini(l, &l.themes[*used.unwrap_or(&f[0])], nights)
            }
        };
        let mut minis: Vec<Mini> = families.iter().map(tile).collect();
        let today = at(&day_theme_id()).unwrap_or(0);
        let sel = if nights {
            let same = Mini {
                name: text("Same").to_string(),
                ..theme_mini(l, &l.themes[today], nights)
            };
            minis.insert(0, same);
            let night = night_theme_id().and_then(|id| family(at(&id)?));
            night.map_or(0, |f| f + 1)
        } else {
            family(today).unwrap_or(0)
        };
        minis.extend(l.refused.iter().map(|r| Mini {
            name: r.name.clone(),
            look: day(cinder_ui::theme::CINDER),
            play: Default::default(),
            sizes: Default::default(),
            crop: false,
            refused: true,
            count: 1,
        }));
        out.push(row("", String::new(), Kind::Themes(minis, sel)));
        acts.push(if nights { NightTile } else { ThemeTile });
        let chosen = adjusted(s, nights);
        if chosen.font_missing() {
            out.push(row(
                "This theme’s font needs the installer’s “Fonts for themes” option",
                String::new(),
                Kind::Note,
            ));
            acts.push(Sec);
        }
        // Or tap the chosen tile again.
        let name = chosen.name;
        out.push(row(
            "Adjust",
            text("Now Playing’s switches for this theme").to_string(),
            Kind::Nav(name),
        ));
        acts.push(Open(if nights {
            Group::AdjustNight
        } else {
            Group::Adjust
        }));
        for (r, a) in art_rows(s, &adjusted(s, nights).id) {
            out.push(r);
            acts.push(a);
        }
        out.push(row(
            "Copy theme folders to cinder_themes on the player: each holds a theme.conf.",
            String::new(),
            Kind::Note,
        ));
        acts.push(Sec);
        out.push(row(THEMES_SITE, String::new(), Kind::Note));
        acts.push(Sec);
    } else {
        let now = colours_id();
        let current = l.theme(&theme_id()).cloned().unwrap_or_default();
        let mut tiles = vec![
            Swatch {
                name: text("Theme’s own").to_string(),
                look: day(crate::looks::own_tokens(l, &current).0),
            },
            Swatch {
                name: cinder_ui::palette::BUILTIN_NAME.to_string(),
                look: day(cinder_ui::theme::CINDER),
            },
        ];
        tiles.extend(l.palettes.iter().map(|p| Swatch {
            name: p.name.clone(),
            look: day(p.tokens),
        }));
        let sel = match now.as_str() {
            "own" => 0,
            "cinder" => 1,
            id => l
                .palettes
                .iter()
                .position(|p| p.id == id)
                .map_or(0, |i| i + 2),
        };
        out.push(row("", String::new(), Kind::Swatches(tiles, sel)));
        acts.push(ColourTile);
        // Colours with an accent of their own keep it unless told otherwise.
        let own = crate::looks::resolve(l, &theme_id(), &now).tokens.accent;
        if own.is_some() {
            let words = ["Keep its own", "Use mine"].map(|w| text(w).to_string());
            out.push(row(
                "This palette sets its own accent",
                String::new(),
                Kind::Pick(words.into(), usize::from(over_theirs())),
            ));
            acts.push(Choice("v5_accent_over", &OVER, 0, 0));
        }
        if own.is_none() || over_theirs() {
            let night = settings::night();
            let step = settings::night_dim(chosen(s).tokens.theme(night, accent()));
            let mut dots: Vec<_> = Accent::ALL
                .map(|a| step.scale_color(a.swatch(night)))
                .into();
            dots.push(step.acc);
            out.push(row(
                "Accent",
                text("The last dot opens every colour").to_string(),
                Kind::Colours(
                    dots,
                    own_accent().map_or(accent().index(), |_| Accent::COUNT),
                ),
            ));
            acts.push(What::Accent);
        }
        for s in &l.skipped {
            let (file, why) = s.split_once(": ").unwrap_or((s, ""));
            out.push(row(
                "Not loaded",
                why.to_string(),
                Kind::Info(file.to_string()),
            ));
            acts.push(Sec);
        }
        out.push(row(
            "Copy .palette files to cinder_palettes on the player.",
            String::new(),
            Kind::Note,
        ));
        acts.push(Sec);
        // Every other colour, and the shapes, are the website's.
        out.push(row(THEMES_SITE, String::new(), Kind::Note));
        acts.push(Sec);
    }
    (out, acts)
}

/// The palette id behind colour tile `k`.
pub fn colour_of(s: &Snapshot, k: usize) -> Option<String> {
    match k {
        0 => Some("own".into()),
        1 => Some("cinder".into()),
        k => Some(s.looks.palettes.get(k - 2)?.id.clone()),
    }
}

/// The toolbar as chosen: 2 to 5 buttons. Where nothing (or junk) is kept, the theme's suggestion
/// (`layout.<size>.toolbar = … places, library`), then Cinder's default. A bar with no button to
/// Settings, where nothing else opens them either, has Places last: else Settings are out of reach.
pub fn tools() -> Vec<Tool> {
    let kept: Vec<Tool> = settings::get("v5_toolbar")
        .unwrap_or_default()
        .split(',')
        .filter_map(Tool::from_token)
        .collect();
    with_way_out(if (BUTTONS.0..=BUTTONS.1).contains(&kept.len()) {
        kept
    } else {
        cinder_ui::np5::theme_tools().unwrap_or_else(|| Tool::DEFAULT.to_vec())
    })
}

fn with_way_out(mut bar: Vec<Tool>) -> Vec<Tool> {
    if !bar.iter().any(way_out) && !places_elsewhere() {
        bar.pop();
        bar.push(Tool::Places);
    }
    bar
}

/// A button that leads to Settings.
fn way_out(t: &Tool) -> bool {
    matches!(t, Tool::Places | Tool::Settings)
}

/// Places opens without the toolbar: the top bar's button, or a swipe on Now Playing.
fn places_elsewhere() -> bool {
    settings::flag("v5_top_bar", false)
        || ["np_swipe_up", "np_swipe_down"]
            .iter()
            .any(|k| settings::get(k).as_deref() == Some("menu"))
}

/// Keeps what the bar will show: else turning the top bar on brought a taken-off button back.
fn save_tools(tools: &[Tool]) -> Option<settings::Save> {
    let words: Vec<&str> = with_way_out(tools.to_vec())
        .iter()
        .map(|t| t.token())
        .collect();
    settings::set("v5_toolbar", &words.join(","))
}

/// Put `want` in slot `i`. The same button twice would be a wasted one, so the two swap.
pub fn set_tool(i: usize, want: Tool) -> Option<settings::Save> {
    let mut now = tools();
    match now.iter().position(|t| *t == want) {
        Some(j) => now.swap(i, j),
        None => now[i] = want,
    }
    save_tools(&now)
}

pub fn size() -> cinder_ui::np5::Size {
    use cinder_ui::np5::Size;
    match settings::get("v5_size").as_deref() {
        Some("huge") => Size::Huge,
        // Never chosen in v0.5: v0.4's largest text size is Huge.
        None if settings::num("ui_scale", 0) >= 140 => Size::Huge,
        _ => Size::Big,
    }
}

/// Library and page rows share directions. Off disables row swipes in the queue too.
pub fn row_swipe() -> Option<cinder_ui::swipe5::Kind> {
    use cinder_ui::swipe5::Kind;
    match settings::get("v5_row_swipe").as_deref() {
        Some("off") => None,
        Some("swapped") => Some(Kind::Swapped),
        _ => Some(Kind::Add),
    }
}

/// The Library's right edge: letters where the sort is by name (else a bar), a bar, or nothing.
pub fn edge() -> cinder_ui::rail5::Edge {
    use cinder_ui::rail5::Edge;
    match settings::get("v5_edge").as_deref() {
        Some("bar") => Edge::Bar,
        Some("off") => Edge::Off,
        _ => Edge::Letters,
    }
}

/// The theme cover for the theme in force (`adjust.rs`).
pub fn cover() -> cinder_ui::np5::Cover {
    use cinder_ui::np5::Cover;
    if crate::adjust::on(crate::adjust::Key::Cover) {
        Cover::Crop
    } else {
        Cover::Whole
    }
}

/// The theme Adjust changes: the day's, or Night's (the day's where Night has none of its own).
pub fn adjusted(s: &Snapshot, night: bool) -> cinder_ui::look::DataLook {
    let id = match night {
        true => night_theme_id().unwrap_or_else(day_theme_id),
        false => day_theme_id(),
    };
    s.looks.theme(&id).cloned().unwrap_or_default()
}

pub fn accent() -> Accent {
    Accent::from_index(settings::num("accent", 0).max(0) as usize)
}

fn at(opts: &[(&str, &str)], key: &str, default: usize) -> usize {
    let v = settings::get(key).unwrap_or_default();
    opts.iter().position(|o| o.0 == v).unwrap_or(default)
}

/// Day, Night, Auto.
fn theme() -> usize {
    match (
        settings::flag("night_sched", false),
        settings::flag("night_now", false),
    ) {
        (true, _) => 2,
        (_, true) => 1,
        _ => 0,
    }
}

/// What can be in slot `i` of the toolbar: the buttons there are, and which of them it holds now
/// (one a theme put there that is not on the list stays until it is changed).
pub fn slot(i: usize) -> Option<(Vec<Tool>, usize)> {
    let bar = tools();
    let now = *bar.get(i)?;
    let mut all = TOOLS.to_vec();
    if !all.contains(&now) {
        all.push(now);
    }
    // The only way out may move to another slot, not be replaced by something else.
    let only = way_out(&now) && bar.iter().filter(|t| way_out(t)).count() == 1;
    if only && !places_elsewhere() {
        all.retain(|t| way_out(t) || bar.contains(t));
    }
    let sel = all.iter().position(|t| *t == now)?;
    Some((all, sel))
}

/// The rows of a page, and what each does. `asking` is the row that was tapped once.
pub fn rows(g: Group, s: &Snapshot, asking: Option<usize>) -> (Vec<Row>, Vec<What>) {
    if g == Group::Licences {
        let r = crate::about::licence_rows();
        let acts = vec![Sec; r.len()];
        return (r, acts);
    }
    if g == Group::Device {
        let r = crate::device::rows();
        let acts = vec![Sec; r.len()];
        return (r, acts);
    }
    if g == Group::Updates {
        return crate::updates::rows(asking.is_some());
    }
    if g == Group::Database {
        return crate::database::rows(s, asking);
    }
    if matches!(g, Group::LibLayout | Group::LibLists) {
        return crate::lib_prefs::rows(g);
    }
    if g == Group::Storage {
        let mut r = crate::device::storage_rows(s);
        let mut acts = vec![Sec; r.len()];
        let (more, what) = crate::usb::storage_rows();
        r.extend(more);
        acts.extend(what);
        return (r, acts);
    }
    if g == Group::Accent {
        return accent_rows(s);
    }
    if matches!(g, Group::Themes | Group::ThemesNight | Group::Colours) {
        return looks_rows(g, s);
    }
    if matches!(g, Group::Adjust | Group::AdjustNight) {
        let night = g == Group::AdjustNight;
        let t = adjusted(s, night);
        let mut out: Vec<(Row, What)> = crate::adjust::rows(&t)
            .into_iter()
            .map(|(r, k)| {
                let what = match r.kind {
                    Kind::Sec | Kind::Note => Sec,
                    _ => What::Adjust(k, night),
                };
                (r, what)
            })
            .collect();
        // Under the note: a skin or a cassette is also picked where the worn theme is changed.
        out.splice(1..1, art_rows(s, &t.id));
        return out.into_iter().unzip();
    }
    let chosen = chosen(s);
    let mut out = Vec::new();
    let mut acts = Vec::new();
    if let Some(note) = settings::unsaved_note().filter(|_| g == Group::All) {
        out.push(Row {
            label: note.into(),
            sub: String::new(),
            kind: Kind::Note,
        });
        acts.push(Sec);
    }
    for (label, sub, what) in lines(g) {
        let words = |o: &[(&str, &str)]| o.iter().map(|o| text(o.1).to_string()).collect();
        let kind = match *what {
            Sec => Kind::Sec,
            Open(Group::Themes) => Kind::Nav(theme_name(s, &day_theme_id())),
            Open(Group::ThemesNight) => Kind::Nav(match night_theme_id() {
                Some(id) => theme_name(s, &id),
                None => text("Same").to_string(),
            }),
            Open(Group::Colours) => Kind::Nav(chosen.colours.clone()),
            Open(Group::Language) => Kind::Nav(language().name().to_string()),
            Open(Group::Database) => Kind::Nav(n_songs(s.library.songs.len())),
            Open(Group::Updates) if !crate::wifi::installed() => continue,
            Options if crate::about::options().is_none() => continue,
            Choice(crate::books::FOLDERS_KEY, ..) if !crate::books::on() => continue,
            Open(Group::Updates) => Kind::Nav(crate::updates::summary()),
            Update => continue, // only `updates.rs` builds this row
            Open(Group::Viz) | VizStyle => Kind::Nav(crate::viz::current_name()),
            Open(_) | OpenSound => Kind::Nav(String::new()),
            Size => Kind::Nav(
                text(match size() {
                    cinder_ui::np5::Size::Big => "Big",
                    cinder_ui::np5::Size::Huge => "Huge",
                })
                .to_string(),
            ),
            Flag("bt_on", d, _) => Kind::Door(settings::flag("bt_on", d)),
            Flag(key, d, _) => Kind::Toggle(settings::flag(key, d)),
            Choice(key, opts, d, _) => Kind::Pick(words(opts), at(opts, key, d)),
            Steps(key, n, d, _) => {
                let v = settings::num(key, d as i32).clamp(1, n as i32);
                Kind::Steps(n, v as usize)
            }
            Theme => Kind::Pick(
                [
                    cinder_ui::i18n::text_with_key("Day", "Theme: day"),
                    text("Night"),
                    text("Auto"),
                ]
                .map(String::from)
                .into(),
                theme(),
            ),
            Night => Kind::Toggle(settings::night()),
            WifiSwitch if !crate::wifi::installed() => continue,
            WifiSwitch => Kind::Door(crate::wifi::on()),
            NetClock if !crate::wifi::installed() => continue,
            NetClock => Kind::Toggle(settings::flag(crate::clock::NET_KEY, false)),
            Zone => crate::zone::row(),
            Sleep => {
                let words = ["Off", "15", "30", "45", "60", "Song end"];
                let s = crate::sleep::Sleep::get();
                Kind::Pick(words.map(|w| text(w).to_string()).into(), s.index())
            }
            UseCinder if chosen.look.id == cinder_ui::palette::BUILTIN_ID => continue,
            UseCinder => Kind::Choice(Glyph::Look),
            ArtTile
            | ThemeTile
            | NightTile
            | ColourTile
            | AccentTile
            | What::Accent
            | What::Adjust(..) => continue,
            // Their pages make their own rows (`lib_prefs.rs`).
            LibLayout | LibList(_) | LibReset => continue,
            Tools => {
                let n = tools().len();
                Kind::Step(vec![Step {
                    text: n.to_string(),
                    less: n > BUTTONS.0,
                    more: n < BUTTONS.1,
                }])
            }
            Slots => Kind::Slots(
                tools()
                    .iter()
                    .map(|t| (*t, t.label().to_string()))
                    .collect(),
            ),
            Time(w) => crate::clock::row(w),
            AlarmPlay => Kind::Icons(
                [
                    (Glyph::Playback, "Last song"),
                    (Glyph::Liked, "Liked"),
                    (Glyph::Stream, "A sound"),
                ]
                .map(|(g, w)| (g, text(w).to_string()))
                .into(),
                Some(crate::alarm::choice()),
            ),
            AlarmVol => {
                let v = crate::alarm::level();
                Kind::Slider(0, 120, v, v.to_string())
            }
            AlarmNote => Kind::Note,
            Do(act, _) if g == Group::Power2 => Kind::Choice(match act {
                ACT_RESTART => Glyph::System,
                crate::ui::ACT_SLEEP => Glyph::Night,
                _ => Glyph::Power,
            }),
            Do(crate::clock::ACT_CLOCK_SET, _) => Kind::Button(Chip::On),
            Do(ACT_RESTART | ACT_POWER_OFF, _) => {
                Kind::Button([Chip::Off, Chip::Asking][(asking == Some(out.len())) as usize])
            }
            Do(..) => Kind::Act(asking == Some(out.len())),
            Version => Kind::Hero(Glyph::System),
            Tip => Kind::Info(String::new()),
            SizePick => Kind::Pick(
                ["Big", "Huge"].map(|w| text(w).to_string()).into(),
                (size() == cinder_ui::np5::Size::Huge) as usize,
            ),
            Start => Kind::Button(Chip::On),
            Songs => Kind::Info(group_thousands(s.library.songs.len())),
            Options => Kind::Info(crate::about::options().unwrap_or(0).to_string()),
            Base => Kind::Info(
                text(match cinder_core::net::base_firmware() {
                    "WALKMAN ONE" => "Walkman One",
                    _ => "Sony stock",
                })
                .to_string(),
            ),
            Battery => Kind::Info(crate::device::battery_line(s.battery)),
            Lang => Kind::Pick(
                installed().iter().map(|l| l.name().to_string()).collect(),
                installed()
                    .iter()
                    .position(|l| *l == language())
                    .unwrap_or(0),
            ),
        };
        // The root's rows carry an icon.
        let kind = match (g, kind) {
            (Group::All, Kind::Nav(v)) => Kind::Entry(v, glyph(what)),
            (_, kind) => kind,
        };
        let mut sub = text(sub).to_string();
        if kind == Kind::Act(true) {
            sub = text("Tap again to do it").to_string();
        }
        match (what, &chosen.missing) {
            (UseCinder, _) => {
                sub = cinder_ui::ui_format!("{name} is on", name = chosen.look.name);
            }
            (Tip, _) if *label == "Analysis" => {
                sub = cinder_ui::ui_format!(
                    "{n} of {all} songs here",
                    n = group_thousands(s.moods.len()),
                    all = group_thousands(s.library.songs.len())
                );
                if s.moods.card_missing {
                    sub.push_str(" · ");
                    sub.push_str(text("SD card missing"))
                }
                if s.moods.fallback {
                    sub.push_str(" · ");
                    sub.push_str(text("Previous analysis"))
                }
            }
            (Open(Group::Clock), _) => sub = crate::clock::summary(),
            (Version, _) => sub = crate::device::build_line(),
            (Do(crate::about::ACT_REPORT, _), _) => {
                if let Some(line) = crate::about::report_line() {
                    sub = line.to_string();
                }
            }
            (Tip, _) if *label == "Queue a song" => match row_swipe() {
                Some(cinder_ui::swipe5::Kind::Swapped) => {
                    sub = text("Swipe its row left for Up Next, right to play it next").into();
                }
                None => sub = text("Hold a song and choose Add to Up Next or Play next").into(),
                _ => {}
            },
            // Help and Welcome, while Controls gives the swipe to something else. Not "add the
            // button": the cassettes and the skins have no toolbar to hold it. The words are
            // `np_swipe`'s: one it does not know is the Shelf.
            (Tip, _)
                if *label == "Shelf"
                    && matches!(
                        settings::get("np_swipe_up").as_deref(),
                        Some(
                            "upnext"
                                | "library"
                                | "menu"
                                | "sound"
                                | "eq"
                                | "bluetooth"
                                | "folders"
                        )
                    ) =>
            {
                sub = text("Set Swipe up on Now Playing to Shelf in Settings, Controls").into();
            }
            (Tip, _) if *label == "Quick panel" && !settings::flag("v5_quick", true) => {
                sub = text("Off. Turn it on in Settings, Controls").into();
            }
            (NetClock, _) => sub = crate::clock::net_sub(),
            (AlarmNote, _) => {
                sub = text(
                    "The player has no speaker: connect headphones or Bluetooth to hear the alarm.",
                )
                .to_string();
                if crate::alarm::choice() == 2 {
                    let name = crate::sound_pages::scape_name();
                    let plays = cinder_ui::ui_format!("A sound plays {name}.", name = name);
                    sub = format!("{plays} {sub}");
                }
            }
            (Flag("bt_on", ..), _) => sub = crate::bt::tile_sub(),
            (WifiSwitch, _) => sub = crate::wifi::tile_sub(),
            (Open(Group::Colours), Some(id)) => {
                sub = cinder_ui::ui_format!("{id} is not on the player: Cinder’s colours", id = id);
            }
            _ => {}
        }
        let label = match what {
            Version => format!("Cinder {}", crate::device::VERSION),
            _ if kind == Kind::Button(Chip::Asking) => text("Tap again").to_string(),
            _ => text(label).to_string(),
        };
        // A note says its words as the label: the row has no other.
        let (label, sub) = match *what {
            AlarmNote => (sub, String::new()),
            _ => (label, sub),
        };
        out.push(Row { label, sub, kind });
        acts.push(*what);
    }
    if g == Group::Welcome {
        out.insert(0, welcome_hero(s));
        acts.insert(0, Sec);
    }
    (out, acts)
}

/// The first start's lead (the live `intro`): how much music was found.
fn welcome_hero(s: &Snapshot) -> Row {
    let n = s.library.songs.len();
    use crate::backend::LoadState;
    let (label, sub) = match n {
        0 if matches!(s.lib, LoadState::None | LoadState::Loading) => {
            (text("Loading…").to_string(), "")
        }
        0 if s.library.only_books() => (
            cinder_ui::audiobooks::n_books(s.library.books.len()),
            "Your audiobooks are in Places",
        ),
        0 => (
            text("No music yet").to_string(),
            "Copy music to the player or the SD card over USB",
        ),
        1 => (
            text("Your music, 1 song").to_string(),
            "Found on the player and the SD card",
        ),
        _ => (
            cinder_ui::ui_format!("Your music, {n} songs", n = group_thousands(n)),
            "Found on the player and the SD card",
        ),
    };
    Row {
        label,
        sub: text(sub).to_string(),
        kind: Kind::Hero(Glyph::Library),
    }
}

fn glyph(what: &What) -> Glyph {
    match what {
        Size => Glyph::Size,
        Open(Group::Look) => Glyph::Look,
        Open(Group::Playback) => Glyph::Playback,
        Open(Group::Library) => Glyph::Library,
        Open(Group::Moods) => Glyph::Similar,
        OpenSound => Glyph::Sound,
        Open(Group::Controls) => Glyph::Gestures,
        Open(Group::Power) => Glyph::Power,
        Open(Group::Clock) => Glyph::Clock,
        _ => Glyph::System,
    }
}

/// A flag row tapped: the other way round, and the shell's action (Sound's Output rows too).
pub(crate) fn flip(key: &str, default: bool, act: i32) -> (Vec<settings::Save>, i32) {
    let on = !settings::flag(key, default);
    let saves = settings::set(key, if on { "1" } else { "0" });
    (saves.into_iter().collect(), act)
}

/// Option `k` of a row was tapped, or the row itself. The files to write, and the shell's action.
pub fn choose(what: What, k: usize, s: &Snapshot) -> (Vec<settings::Save>, i32) {
    let save = |key: &str, v: &str| settings::set(key, v).into_iter().collect::<Vec<_>>();
    match what {
        // The device keeps this one itself (the shell's action writes it).
        Flag("battery_care_now", d, act) => {
            let on = !settings::flag("battery_care_now", d);
            settings::remember("battery_care_now", if on { "1" } else { "0" });
            (vec![], act)
        }
        Flag(key, d, act) => flip(key, d, act),
        Choice(key, opts, _, act) => match opts.get(k) {
            Some(o) => (save(key, o.0), act),
            None => (vec![], 0),
        },
        Steps(key, n, _, act) => (save(key, &(k + 1).min(n).to_string()), act),
        LibLayout | LibList(_) | LibReset => (crate::lib_prefs::choose(what, k), 0),
        Theme => {
            settings::remember("night_now", if k == 1 { "1" } else { "0" });
            let auto = if k == 2 { "1" } else { "0" };
            // Only a change of Auto is kept: Night by hand ends with the run, as in v0.4.
            let kept = settings::flag("night_sched", false) != (k == 2);
            let saves = if kept {
                save("night_sched", auto)
            } else {
                vec![]
            };
            (saves, super::ui::ACT_THEME)
        }
        Night => {
            // By hand, so Auto steps aside until it is chosen again.
            let on = !settings::night();
            let auto = settings::flag("night_sched", false);
            settings::remember("night_now", if on { "1" } else { "0" });
            let saves = if auto {
                save("night_sched", "0")
            } else {
                vec![]
            };
            (saves, super::ui::ACT_THEME)
        }
        Sleep => {
            crate::sleep::Sleep::of(k).set();
            (vec![], 0)
        }
        // The last dot is the listener's own colour: until one is picked, the one in use.
        What::Accent if k == Accent::COUNT => {
            let now = accent().tokens(false).acc;
            let hex = own_accent().unwrap_or(now);
            (save("v5_accent", &format!("#{hex:06x}")), 0)
        }
        What::Accent => {
            let mut saves = save("accent", &k.to_string());
            saves.extend(save("v5_accent", ""));
            (saves, 0)
        }
        // − takes the last button off; + adds the first one the bar does not have.
        Tools => {
            let mut now = tools();
            if k == 0 && now.len() > BUTTONS.0 {
                now.pop();
            } else if k == 1 && now.len() < BUTTONS.1 {
                now.extend(TOOLS.iter().find(|t| !now.contains(t)));
            }
            (save_tools(&now).into_iter().collect(), 0)
        }
        Time(w) => {
            crate::clock::step(w, k);
            (crate::clock::keep(w).into_iter().collect(), 0)
        }
        Do(ACT_SETTINGS_RESET, _) => (settings::reset(), ACT_SETTINGS_RESET),
        Do(act, _) => (vec![], act),
        WifiSwitch => (vec![], crate::wifi::choose(crate::wifi::Do::Switch).act),
        NetClock => crate::clock::net_toggle(),
        Zone => crate::zone::step(k),
        AlarmPlay => {
            let saves = settings::set(crate::alarm::PLAY_KEY, &k.min(2).to_string());
            (saves.into_iter().collect(), 0)
        }
        // Dragged, not tapped (`ui/sound_ui.rs`).
        AlarmVol | AlarmNote => (vec![], 0),
        Lang => match installed().get(k) {
            Some(l) => (save("language", l.token()), 0),
            None => (vec![], 0),
        },
        ArtTile => {
            let (names, _) = crate::art_choice::names();
            let name = k.checked_sub(1).and_then(|i| names.get(i));
            let save = crate::art_choice::pick(&theme_id(), name.map(String::as_str));
            (save.into_iter().collect(), 0)
        }
        What::Adjust(key, night) => (crate::adjust::choose(&adjusted(s, night), key, k), 0),
        UseCinder => {
            let mut saves = save("v5_theme", "cinder");
            saves.extend(save("v5_theme_night", ""));
            saves.extend(save("v5_theme_trial", ""));
            (saves, 0)
        }
        SizePick => (save("v5_size", ["big", "huge"][k.min(1)]), 0),
        Sec | Update | Open(_) | OpenSound | Size | Version | Base | Songs | Options | Battery
        | ThemeTile | NightTile | Tip | Start | ColourTile | AccentTile | VizStyle | Slots => {
            (vec![], 0)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_style_of_v0_4_carries_over() {
        let _turn = crate::settings::fresh();
        let _ = crate::settings::set("style", "terminal");
        assert_eq!(super::day_theme_id(), "terminal");
        let _ = crate::settings::set("style", "cassette");
        assert_eq!(super::day_theme_id(), "cassette-clear");
        let _ = crate::settings::set("style", "winamp");
        assert_eq!(super::day_theme_id(), "winamp-ember");
        let _ = crate::settings::set("style", "clock");
        let _ = crate::settings::set("v5_theme", "ledger");
        assert_eq!(super::day_theme_id(), "ledger");
    }

    use super::*;

    const ALL: [Group; 25] = [
        Group::Welcome,
        Group::Help,
        Group::Viz,
        Group::Database,
        Group::Storage,
        Group::Language,
        Group::Adjust,
        Group::AdjustNight,
        Group::Themes,
        Group::ThemesNight,
        Group::Colours,
        Group::Accent,
        Group::Quick,
        Group::Power2,
        Group::All,
        Group::Look,
        Group::Playback,
        Group::Library,
        Group::Controls,
        Group::Power,
        Group::Clock,
        Group::System,
        Group::About,
        Group::Licences,
        Group::Device,
    ];

    /// The first start leads with the music found and ends with Start; Help opens it again.
    #[test]
    fn welcome_ends_in_start_and_help_reopens_it() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        let (page, acts) = rows(Group::Welcome, &s, None);
        assert!(matches!(page[0].kind, Kind::Hero(_)));
        // Nothing has asked for the library yet: it is not said to be empty.
        assert_eq!(page[0].label, "Loading…");
        // "Theme" is Look's word for something else; this choice is its "Day or night".
        assert_eq!(
            page[acts.iter().position(|a| *a == Theme).unwrap()].label,
            "Day or night"
        );
        assert_eq!(acts.last(), Some(&Start));
        choose(SizePick, 1, &s);
        assert_eq!(size(), cinder_ui::np5::Size::Huge);
        let (_, help) = rows(Group::Help, &s, None);
        assert_eq!(help.last(), Some(&Open(Group::Welcome)));
    }

    /// Help leads with the way back to Sony's player, and does not teach a panel that is off.
    #[test]
    fn help_leads_with_the_way_back() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        let sub = |name: &str| {
            let (page, _) = rows(Group::Help, &s, None);
            page.iter()
                .find(|r| r.label == name)
                .expect(name)
                .sub
                .clone()
        };
        let (page, _) = rows(Group::Help, &s, None);
        assert_eq!(page[0].label, "THE WAY BACK TO SONY");
        // Only a swipe on Now Playing opens the Shelf, and Controls can give it to something else.
        assert_eq!(sub("Shelf"), "Swipe up on Now Playing");
        let _ = settings::set("np_swipe_up", "library");
        let set_back = "Set Swipe up on Now Playing to Shelf in Settings, Controls";
        assert_eq!(sub("Shelf"), set_back);
        // The Welcome page, reopened from Help, says the same.
        let (welcome, _) = rows(Group::Welcome, &s, None);
        let shelf = welcome.iter().find(|r| r.label == "Shelf").unwrap();
        assert_eq!(shelf.sub, set_back);
        assert_eq!(sub("Quick panel"), "Pull down from the top edge");
        let _ = settings::set("v5_quick", "0");
        assert_eq!(sub("Quick panel"), "Off. Turn it on in Settings, Controls");
    }

    /// Every row of every page draws, and choosing option 0 of each then reading it back shows it.
    #[test]
    fn every_choice_is_kept_and_shown() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        for g in ALL {
            let (rows, acts) = rows(g, &s, None);
            assert_eq!(rows.len(), acts.len());
            // A row there hides another (Next songs at night): adjust.rs tests its own.
            if matches!(g, Group::Adjust | Group::AdjustNight) {
                continue;
            }
            for (i, what) in acts.iter().enumerate() {
                let n = match &rows[i].kind {
                    Kind::Pick(o, _) => o.len(),
                    Kind::Steps(n, _) => *n,
                    Kind::Colours(c, _) => c.len(),
                    _ => 0,
                };
                for k in 0..n {
                    choose(*what, k, &s);
                    let (now, _) = super::rows(g, &s, None);
                    // A shorter bar drops its last slots: find the row again by its words.
                    let Some(j) = now.iter().position(|r| r.label == rows[i].label) else {
                        continue;
                    };
                    let got = match &now[j].kind {
                        Kind::Pick(_, sel) | Kind::Colours(_, sel) => *sel,
                        Kind::Steps(_, at) => at - 1,
                        other => panic!("{other:?}"),
                    };
                    assert_eq!(got, k, "{g:?} {}", rows[i].label);
                }
                if let Kind::Toggle(was) = rows[i].kind {
                    choose(*what, 0, &s);
                    let (now, _) = super::rows(g, &s, None);
                    let j = now.iter().position(|r| r.label == rows[i].label).unwrap();
                    assert_eq!(now[j].kind, Kind::Toggle(!was), "{}", rows[i].label);
                }
            }
        }
    }

    /// System lists Language, Storage and Reset settings; choosing a language keeps v0.4's token;
    /// Reset settings clears the settings and answers the shell's reset action.
    #[test]
    fn system_has_language_storage_and_reset() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        let (rows, acts) = rows(Group::System, &s, None);
        let at = |l: &str| rows.iter().position(|r| r.label == l).unwrap();
        assert!(at("Language") < at("Storage") && at("Storage") < at("Device"));
        assert_eq!(rows[at("Reset settings")].kind, Kind::Act(false));
        assert_eq!(acts[at("Language")], Open(Group::Language));
        let (rows, acts) = rows_of_language(&s);
        assert_eq!(rows[0].kind, Kind::Pick(vec!["English".into()], 0));
        choose(acts[0], 0, &s);
        assert_eq!(settings::get("language").as_deref(), Some("en"));
        let _ = settings::set("brightness", "5");
        let (saves, act) = choose(acts_of(Group::System, "Reset settings", &s), 0, &s);
        assert_eq!(act, ACT_SETTINGS_RESET);
        assert!(saves.is_empty(), "no file in a test");
        assert_eq!(settings::get("brightness"), None);
    }

    fn rows_of_language(s: &Snapshot) -> (Vec<Row>, Vec<What>) {
        rows(Group::Language, s, None)
    }

    fn acts_of(g: Group, label: &str, s: &Snapshot) -> What {
        let (rows, acts) = rows(g, s, None);
        acts[rows.iter().position(|r| r.label == label).unwrap()]
    }

    /// Picking a button another slot holds swaps them; the bar is never left with two the same.
    #[test]
    fn the_toolbar_never_holds_a_button_twice() {
        let _turn = settings::fresh();
        assert_eq!(tools(), Tool::DEFAULT);
        let s = Snapshot::default();
        let _ = set_tool(0, Tool::UpNext);
        assert_eq!(tools()[..2], [Tool::UpNext, Tool::Library]);
        // − and + stop at two and at five, and + brings one that is not there.
        for want in [3, 2, 2] {
            choose(Tools, 0, &s);
            assert_eq!(tools().len(), want);
        }
        for want in [3, 4, 5, 5] {
            choose(Tools, 1, &s);
            assert_eq!(tools().len(), want);
        }
        let all: std::collections::HashSet<_> = tools().iter().map(|t| t.token()).collect();
        assert_eq!(all.len(), 5);
        let _ = settings::set("v5_toolbar", "junk,library");
        assert_eq!(tools(), Tool::DEFAULT, "one button is not a bar");
    }

    /// Without Places or Settings on the bar nothing opened Settings again, so neither − nor a
    /// slot's list takes the last of them off.
    #[test]
    fn the_toolbar_keeps_a_way_to_settings() {
        let _turn = settings::fresh();
        let s = Snapshot::default();
        for _ in 0..3 {
            choose(Tools, 0, &s);
        }
        assert!(tools().iter().any(way_out), "after −: {:?}", tools());
        let before = tools();
        let i = before.iter().position(way_out).unwrap();
        for t in slot(i).unwrap().0 {
            let _ = set_tool(i, t);
            assert!(tools().iter().any(way_out), "{t:?}: {:?}", tools());
            let _ = save_tools(&before);
        }
        assert!(slot(i).unwrap().0.contains(&Tool::Settings));

        // What one − leaves on the bar is what is kept: the top bar coming on changes nothing.
        let _ = settings::set("v5_toolbar", "library,upnext,bluetooth,places");
        choose(Tools, 0, &s);
        let shown = tools();
        let _ = settings::set("v5_top_bar", "1");
        assert_eq!(tools(), shown);
        let _ = settings::set("v5_top_bar", "0");

        // A bar kept without them, by an earlier version or by hand, is let out too.
        let _ = settings::set("v5_toolbar", "library,upnext,bluetooth");
        assert_eq!(tools(), [Tool::Library, Tool::UpNext, Tool::Places]);
        // Where Places opens another way, the bar is the listener's.
        for (key, v) in [("v5_top_bar", "1"), ("np_swipe_down", "menu")] {
            let _ = settings::set(key, v);
            assert_eq!(tools().last(), Some(&Tool::Bluetooth), "{key}");
            assert!(slot(0).unwrap().0.contains(&Tool::Lyrics));
            let _ = settings::set(key, "");
        }
    }

    /// Every setting is reached from one page only (the Quick panel and Power's menu repeat
    /// brightness and Bluetooth by design), and the ones that moved are where they belong.
    #[test]
    fn every_settings_key_is_on_one_page() {
        use crate::sound::{self, Do as D, Page};
        let mut seen: std::collections::HashMap<&str, String> = Default::default();
        let mut note = |key: &'static str, page: String| {
            let was = seen.insert(key, page.clone());
            assert!(was.is_none() || was == Some(page), "{key} is on two pages");
        };
        for g in ALL
            .into_iter()
            .filter(|g| !matches!(g, Group::Quick | Group::Power2))
        {
            for (_, _, what) in lines(g) {
                if let Flag(k, ..) | Choice(k, ..) | Steps(k, ..) = what {
                    note(k, format!("{g:?}"));
                }
            }
        }
        for p in [
            Page::Main,
            Page::Eqs,
            Page::Eq,
            Page::Tone,
            Page::More,
            Page::Dac,
            Page::Curve,
            Page::Nc,
            Page::Scapes,
        ] {
            for d in sound::rows(p).1 {
                if let D::Flag(k, ..) | D::FxType(_, k, _) | D::AdvType(_, k, _) = d {
                    note(k, format!("{p:?}"));
                }
                // Even the volume keeps ReplayGain's two keys (the album one shows with Tags).
                if d == D::Even {
                    note("replaygain", format!("{p:?}"));
                    note("replaygain_album", format!("{p:?}"));
                }
            }
        }
        for k in [
            "brightness",
            "v5_top_bar",
            "v5_edge",
            "night_from",
            "night_until",
            "home_screen",
            "v5_park",
            "volume_limit",
            "replaygain",
            "replaygain_album",
            "dsd_native",
            "ignore_the",
            "v5_folders",
            "v5_book_folders",
            "v5_row_swipe",
            "v5_bars",
            "v5_quick",
            "hold_buttons",
            "shuffle_by",
            "np_swipe_up",
            "np_swipe_down",
            "screen_off",
            "auto_off",
            "bt_idle_off",
            "battery_care_now",
            "alarm",
        ] {
            assert!(seen.contains_key(k), "{k} is on no page");
        }
    }
}
