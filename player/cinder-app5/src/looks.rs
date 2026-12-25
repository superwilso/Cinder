//! Themes and palettes (`docs/PLAN_v0.5.md` T1): the folders are read on the backend thread, and
//! the UI resolves the theme and colours in use from what was read, once per change.
//!
//! The theme is `v5_theme` (Cinder's when unset). The colours are `v5_colours`: `own`, the theme's
//! own, or a palette's id. Unset, they are the palette v0.4 last used (`palette`), so nobody's
//! colours change on the way to v0.5.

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
    /// Built-in themes, Cinder first, then the folder's by id.
    pub themes: Vec<DataLook>,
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
            refused: Vec::new(),
            user_font: None,
        }
    }

    pub fn theme(&self, id: &str) -> Option<&DataLook> {
        self.themes.iter().find(|t| t.id == id)
    }

    pub fn palette(&self, id: &str) -> Option<&Palette> {
        self.palettes.iter().find(|p| p.id == id)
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
    l.themes.extend(ok);
    l.refused = refused;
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
        .filter(|t| !look::builtins().iter().any(|b| b.id == t.id))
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
    let mut look = l.theme(theme).cloned().unwrap_or_default();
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
        assert_eq!(l, Looks::builtin());
        write_verdicts(&d, &l);
        assert!(!d.exists(), "nothing is made where there was nothing");
    }
}
