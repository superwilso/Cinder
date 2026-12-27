//! Themes and palettes (`docs/PLAN_v0.5.md` T1): the folders are read on the backend thread, and
//! the UI resolves the theme and colours in use from what was read, once per change.
//!
//! The theme is `v5_theme` (Cinder's when unset). The colours are `v5_colours`: `own`, the theme's
//! own, or a palette's id. Unset, they are the palette v0.4 last used (`palette`), so nobody's
//! colours change on the way to v0.5.
//!
//! Every theme is listed without its pictures. Only the one in force has them ([`dress`]), so a
//! drive full of themes costs no memory, and nothing is decoded on the UI thread.

use cinder_ui::look::import::Import;
use cinder_ui::look::{self, DataLook, Refused};
use cinder_ui::palette::{self, Palette};
use cinder_ui::theme::{Tokens, CINDER};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// What the two folders hold, with what ships inside Cinder.
#[derive(Clone, Debug, PartialEq)]
pub struct Looks {
    /// Built-in palettes, then the folder's (a file replaces a built-in of its id), by name.
    pub palettes: Vec<Palette>,
    /// "file: why", for each palette file that did not load.
    pub skipped: Vec<String>,
    /// Built-in themes, Cinder first, then the folder's by id, then the bundle's (one the folder
    /// also has is the folder's). None has its pictures.
    pub themes: Vec<DataLook>,
    /// The ids of those that are the bundle's.
    pub bundled: Vec<String>,
    /// The theme in force with its pictures, once the backend has read them.
    pub dressed: Option<DataLook>,
    pub refused: Vec<Refused>,
    /// The listener's `cinder_font.ttf`, when there is one that loads.
    pub user_font: Option<UserFont>,
}

#[derive(Clone, PartialEq)]
pub struct UserFont {
    hash: u64,
    pub font: look::files::FontRef,
}

impl std::fmt::Debug for UserFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UserFont({:x})", self.hash)
    }
}

impl Default for Looks {
    fn default() -> Looks {
        Looks::builtin()
    }
}

impl Looks {
    pub fn builtin() -> Looks {
        let mut palettes = palette::builtins();
        palettes.sort_by(|a, b| a.name.cmp(&b.name));
        Looks {
            palettes,
            skipped: Vec::new(),
            themes: look::builtins(),
            bundled: Vec::new(),
            dressed: None,
            refused: Vec::new(),
            user_font: None,
        }
    }

    pub fn theme(&self, id: &str) -> Option<&DataLook> {
        self.themes.iter().find(|t| t.id == id)
    }

    /// Theme `id` has pictures, or may have them from the drive, and the backend has not read them.
    pub fn undressed(&self, id: &str) -> bool {
        self.dressed.as_ref().is_none_or(|d| d.id != id) && self.theme(id).is_some_and(has_files)
    }

    pub fn palette(&self, id: &str) -> Option<&Palette> {
        self.palettes.iter().find(|p| p.id == id)
    }
}

fn has_files(t: &DataLook) -> bool {
    !t.sheets.is_empty() || t.files.names.iter().any(Option::is_some)
}

/// Theme `id` as it is drawn: with its pictures and font, or with those of `art`, a skin or tape
/// from the drive. A theme whose files are gone or damaged since it was listed is Cinder's look
/// under its id, so there is always a way out. `contents`: where its folder is.
pub fn dress(l: &Looks, id: &str, art: Option<&Import>, contents: &Path) -> DataLook {
    let decode = cinder_core::png_rgba::decode_png_rgba;
    let Some(listed) = l.theme(id) else {
        return DataLook::default();
    };
    if !has_files(listed) {
        return listed.clone();
    }
    let dir = contents.join(look::DIR_NAME).join(id);
    let held = (l.bundled.iter().any(|b| b == id)).then(|| look::bundle::files_of(id));
    let attach = |mut d: DataLook| {
        let errs = match &held {
            Some(held) => look::bundle::attach(&mut d, held, decode, &l.palettes),
            None => look::files::attach(&mut d, &dir, decode, &l.palettes),
        };
        (d, errs)
    };
    let conf = || match &held {
        Some(h) => String::from_utf8(h.get(look::FILE_NAME)?.clone()).ok(),
        None => std::fs::read_to_string(dir.join(look::FILE_NAME)).ok(),
    };
    if let Some((art, conf)) = art.and_then(|a| Some((a, conf()?))) {
        let (worn, mut errs) = DataLook::worn(id, &conf, art);
        let (d, more) = attach(worn);
        errs.extend(more);
        if errs.is_empty() {
            crate::art_choice::set_bad(false);
            return d;
        }
        crate::art_choice::set_bad(true);
        eprintln!(
            "cinder-app5: theme {id} cannot wear that: {}",
            errs.join("; ")
        );
    }
    let (d, errs) = attach(listed.clone());
    if errs.is_empty() {
        return d;
    }
    eprintln!("cinder-app5: theme {id}: {}", errs.join("; "));
    DataLook {
        id: d.id,
        name: d.name,
        ..Default::default()
    }
}

/// Read `contents`'s `cinder_palettes/` and `cinder_themes/`. A folder that is missing is empty.
pub fn read(contents: &Path) -> Looks {
    let mut l = Looks::builtin();
    let (own, skipped) = palette::read_folder(&contents.join(palette::DIR_NAME));
    for p in own {
        l.palettes.retain(|b| b.id != p.id);
        l.palettes.push(p);
    }
    l.palettes.sort_by(|a, b| a.name.cmp(&b.name));
    l.skipped = skipped;
    let (ok, refused) = look::read_folder(
        &contents.join(look::DIR_NAME),
        &l.palettes,
        cinder_core::png_rgba::decode_png_rgba,
    );
    // They have been read once, to say what is wrong with them. `dress` reads them again.
    l.themes.extend(ok.into_iter().map(DataLook::undressed));
    l.refused = refused;
    let there = |id: &str| l.refused.iter().any(|r| r.id == id) || l.theme(id).is_some();
    let more: Vec<_> = (look::bundle::themes().into_iter())
        .filter(|t| !there(&t.id))
        .collect();
    l.bundled = more.iter().map(|t| t.id.clone()).collect();
    l.themes.extend(more);
    l
}

/// `cinder_font.ttf` at the top of the drive (v0.4's), drawn for all Sans text. Read again with the
/// folders, so also after USB storage; parsed only when its bytes changed from `was`.
pub fn user_font(contents: &Path, was: Option<&UserFont>) -> Option<UserFont> {
    use cinder_ui::text::{parse_font, USER_FONT_MAX};
    let file = std::fs::File::open(contents.join("cinder_font.ttf")).ok()?;
    let mut bytes = Vec::new();
    // One byte past the limit says "too big" without reading a huge file into memory.
    let most = USER_FONT_MAX as u64 + 1;
    file.take(most).read_to_end(&mut bytes).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    let hash = h.finish();
    if let Some(was) = was.filter(|w| w.hash == hash) {
        return Some(was.clone());
    }
    let font = (bytes.len() <= USER_FONT_MAX)
        .then(|| parse_font(bytes))
        .flatten();
    let words = match font {
        Some(_) => "in use for the UI's text",
        None => "not used (not a font, or over 2 MB)",
    };
    eprintln!("cinder-app5: cinder_font.ttf: {words}");
    font.map(|f| UserFont {
        hash,
        font: look::files::FontRef(Arc::new(f)),
    })
}

/// The themes' verdicts beside them, for Flint: written only when they changed, and only when
/// the folder is there.
pub fn write_verdicts(contents: &Path, l: &Looks) {
    let dir = contents.join(look::DIR_NAME);
    if !dir.is_dir() {
        return;
    }
    let path = dir.join("verdicts.tsv");
    let folder: Vec<DataLook> = l
        .themes
        .iter()
        .filter(|t| !look::builtins().iter().any(|b| b.id == t.id) && !l.bundled.contains(&t.id))
        .cloned()
        .collect();
    let body = look::verdicts(&folder, &l.refused);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        if let Err(e) = cinder_core::write_atomic(path.to_string_lossy().as_ref(), &body) {
            eprintln!("cinder-app5: verdicts.tsv not written: {e}");
        }
    }
}

/// The theme and colours in force, from what is chosen and what loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub look: DataLook,
    pub tokens: Tokens,
    /// The Colours row's value.
    pub colours: String,
    /// A palette that was asked for and is not there: Cinder's colours instead.
    pub missing: Option<String>,
}

/// What "the theme's own" colours are, and the palette it named when that is missing.
pub fn own_tokens(l: &Looks, t: &DataLook) -> (Tokens, Option<String>) {
    t.own_tokens(&l.palettes)
}

/// `theme` and `colours` as stored (`own`, or a palette's id).
pub fn resolve(l: &Looks, theme: &str, colours: &str) -> Chosen {
    let dressed = l.dressed.as_ref().filter(|d| d.id == theme);
    let mut look = dressed.or(l.theme(theme)).cloned().unwrap_or_default();
    let text = cinder_ui::i18n::text;
    let (tokens, colours, missing) = match colours {
        "own" | "" => {
            let (t, missing) = own_tokens(l, &look);
            (t, text("Theme’s own").to_string(), missing)
        }
        palette::BUILTIN_ID => (CINDER, palette::BUILTIN_NAME.to_string(), None),
        id => match l.palette(id) {
            Some(p) => (p.tokens, p.name.clone(), None),
            None => (
                CINDER,
                palette::BUILTIN_NAME.to_string(),
                Some(id.to_string()),
            ),
        },
    };
    // Another palette may bring colours its pictures were not made for.
    look.files = look.files.readable_for(&tokens);
    Chosen {
        look,
        tokens,
        colours,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("app5-looks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("cinder_palettes")).unwrap();
        std::fs::create_dir_all(d.join("cinder_themes")).unwrap();
        d
    }

    #[test]
    fn the_folders_load_and_the_choice_resolves() {
        let d = dir("load");
        let pal = d.join("cinder_palettes");
        std::fs::write(
            pal.join("night-owl.palette"),
            "name = Night Owl\nday.bg = #101418\n",
        )
        .unwrap();
        std::fs::write(pal.join("neon.palette"), "day.faint = #0e0d0c\n").unwrap();
        std::fs::write(pal.join("big.palette"), "#".repeat(20_000)).unwrap();
        let th = d.join("cinder_themes");
        std::fs::create_dir_all(th.join("mine")).unwrap();
        std::fs::write(
            th.join("mine/theme.conf"),
            "format = 2\nname = Mine\npalette = night-owl\n",
        )
        .unwrap();
        std::fs::create_dir_all(th.join("lost")).unwrap();
        std::fs::write(th.join("lost/theme.conf"), "format = 2\npalette = gone\n").unwrap();
        std::fs::create_dir_all(th.join("bad")).unwrap();
        std::fs::write(th.join("bad/theme.conf"), "format = 2\nrow = cards\n").unwrap();
        let l = read(&d);
        assert!(l.palette("night-owl").is_some() && l.palette("paper").is_some());
        assert_eq!(l.skipped.len(), 2, "{:?}", l.skipped);
        assert!(l
            .skipped
            .iter()
            .any(|s| s.starts_with("big.palette") && s.contains("larger")));
        assert_eq!(l.themes[0].id, "cinder");
        assert!(l.theme("mine").is_some() && l.theme("paper-soft").is_some());
        assert_eq!(l.refused.len(), 1);

        // A palette chosen in v0.4 keeps its colours; the theme's own follows the theme.
        let c = resolve(&l, "cinder", "night-owl");
        assert_eq!(c.tokens.day.bg, 0x101418);
        assert_eq!((c.colours.as_str(), c.missing), ("Night Owl", None));
        let c = resolve(&l, "mine", "own");
        assert_eq!(c.tokens.day.bg, 0x101418);
        assert_eq!(
            resolve(&l, "paper-soft", "own").tokens,
            l.palette("paper").unwrap().tokens
        );
        // Missing: Cinder's colours, and it says which.
        let c = resolve(&l, "lost", "own");
        assert_eq!((c.tokens, c.missing.as_deref()), (CINDER, Some("gone")));
        let c = resolve(&l, "cinder", "gone");
        assert_eq!((c.tokens, c.missing.as_deref()), (CINDER, Some("gone")));
        // An unknown theme is Cinder.
        assert_eq!(resolve(&l, "nope", "own").look, DataLook::default());

        write_verdicts(&d, &l);
        let v = std::fs::read_to_string(th.join("verdicts.tsv")).unwrap();
        assert!(v.contains("mine\tok") && v.contains("bad\tline 2"), "{v}");
        let at = std::fs::metadata(th.join("verdicts.tsv"))
            .unwrap()
            .modified()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_verdicts(&d, &l);
        let again = std::fs::metadata(th.join("verdicts.tsv"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(at, again, "unchanged verdicts are not written again");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A drive with the bundle's Pixel theme copied to it as `id`.
    fn with_pixel(tag: &str, id: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let d = dir(tag);
        let to = d.join("cinder_themes").join(id);
        std::fs::create_dir_all(&to).unwrap();
        for (name, bytes) in look::bundle::files_of("pixel") {
            std::fs::write(to.join(name), bytes).unwrap();
        }
        (d, to)
    }

    #[test]
    fn only_the_theme_in_force_has_its_pictures() {
        let (d, mine) = with_pixel("dress", "mine");
        let mut l = read(&d);
        assert!(l.themes.iter().all(|t| t.files.bytes() == 0));
        assert!((l.themes.iter().flat_map(|t| &t.sheets)).all(|s| s.px.is_none()));

        // The folder's and the bundle's come out the same; one without pictures needs no reading.
        let own = dress(&l, "mine", None, &d);
        let bundled = dress(&l, "pixel", None, &d);
        assert!(own.files.bytes() > 0);
        assert_eq!(own.files, bundled.files);
        assert!(l.undressed("mine") && l.undressed("pixel"));
        assert!(!l.undressed("cinder") && !l.undressed("nope"));
        assert_eq!(dress(&l, "nope", None, &d), DataLook::default());

        // What is drawn is the dressed one, and only under its own id.
        l.dressed = Some(own.clone());
        assert!(!l.undressed("mine") && l.undressed("pixel"));
        assert_eq!(resolve(&l, "mine", "own").look.files, own.files);
        assert_eq!(resolve(&l, "pixel", "own").look.files.bytes(), 0);

        // A picture gone since: Cinder's look under the theme's name, never half a theme.
        std::fs::remove_file(mine.join("frame.png")).unwrap();
        let gone = dress(&l, "mine", None, &d);
        assert_eq!((gone.id.as_str(), gone.name), ("mine", own.name));
        assert_eq!((gone.files, gone.sheets), Default::default());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_bundle_is_listed_last_and_a_folder_of_the_same_name_wins() {
        let (d, mine) = with_pixel("bundle", "pixel");
        let conf = mine.join(look::FILE_NAME);
        std::fs::write(&conf, "format = 2\nname = Changed\n").unwrap();
        let l = read(&d);
        let ids: Vec<&str> = l.themes.iter().map(|t| t.id.as_str()).collect();
        let at = |id: &str| ids.iter().position(|i| *i == id);
        assert_eq!(l.theme("pixel").unwrap().name, "Changed");
        assert_eq!(ids.iter().filter(|i| **i == "pixel").count(), 1);
        assert!(at("terminal") < at("pixel") && at("pixel") < at("cassette-clear"));
        assert!(!l.bundled.contains(&"pixel".to_string()));
        // Flint hears of the folder's, not of the bundle's.
        write_verdicts(&d, &l);
        let v = std::fs::read_to_string(d.join("cinder_themes/verdicts.tsv")).unwrap();
        assert!(v.contains("pixel\tok") && !v.contains("cassette"), "{v}");
        // One that does not load says why: the bundle's must not hide that.
        std::fs::write(&conf, "format = 2\nrow = cards\n").unwrap();
        let l = read(&d);
        assert!(l.theme("pixel").is_none() && l.refused.len() == 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn every_theme_of_the_bundle_draws_with_all_its_files() {
        let d = std::env::temp_dir().join(format!("app5-looks-all-{}", std::process::id()));
        let l = read(&d);
        assert!(l.bundled.len() >= 20 && l.refused.is_empty());
        for id in &l.bundled {
            let t = dress(&l, id, None, &d);
            let bare = l.theme(id).unwrap();
            assert_eq!(
                &t.clone().undressed(),
                bare,
                "{id} fell back to Cinder's look"
            );
            assert!(t.sheets.iter().all(|s| s.px.is_some()), "{id}");
        }
    }

    #[test]
    fn a_theme_wears_what_is_on_the_drive_and_keeps_its_own_when_that_does_not_fit() {
        use cinder_ui::look::import::Sheet;
        let _turn = crate::settings::fresh();
        let d = std::env::temp_dir().join(format!("app5-looks-worn-{}", std::process::id()));
        let l = read(&d);
        let own = dress(&l, "winamp-ember", None, &d);
        let art = |side: usize| Import {
            sheets: vec![(
                "cbuttons".into(),
                Sheet {
                    w: side,
                    h: side,
                    px: vec![!0; side * side],
                },
            )],
            ..Default::default()
        };
        let buttons = |t: &DataLook| {
            t.sheets
                .iter()
                .find(|s| s.name == "cbuttons")
                .unwrap()
                .px
                .clone()
        };
        let worn = dress(&l, "winamp-ember", Some(&art(300)), &d);
        assert_eq!(buttons(&worn).unwrap().w, 300);
        assert_eq!(worn.id, own.id);
        // Too small for the theme's cuts.
        assert_eq!(dress(&l, "winamp-ember", Some(&art(2)), &d), own);
    }

    #[test]
    fn the_listeners_font_is_read_refused_and_gone_with_its_file() {
        let d = dir("font");
        let at = d.join("cinder_font.ttf");
        assert_eq!(user_font(&d, None), None);
        std::fs::write(&at, "not a font").unwrap();
        assert_eq!(user_font(&d, None), None);
        let good = include_bytes!("../../cinder-ui/assets/fonts/HankenGrotesk-Bold.ttf");
        std::fs::write(&at, good).unwrap();
        let first = user_font(&d, None).expect("a real font");
        assert_eq!(
            user_font(&d, Some(&first)),
            Some(first.clone()),
            "the same file is not parsed twice"
        );
        // A real font, padded past the limit.
        let mut big = good.to_vec();
        big.resize(cinder_ui::text::USER_FONT_MAX + 1, 0);
        std::fs::write(&at, big).unwrap();
        assert_eq!(user_font(&d, Some(&first)), None, "too big");
        std::fs::remove_file(&at).unwrap();
        assert_eq!(user_font(&d, Some(&first)), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn no_folders_is_the_built_ins() {
        let d = std::env::temp_dir().join(format!("app5-looks-none-{}", std::process::id()));
        let l = read(&d);
        let mut plain = l.clone();
        plain.themes.retain(|t| !l.bundled.contains(&t.id));
        plain.bundled.clear();
        assert_eq!(plain, Looks::builtin());
        write_verdicts(&d, &l);
        assert!(!d.exists(), "nothing is made where there was nothing");
    }
}
