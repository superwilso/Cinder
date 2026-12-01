//! Themes and palettes (`docs/PLAN_v0.5.md` T1): the folders are read on the backend thread, and
//! the UI resolves the theme and colours in use from what was read, once per change.
//!
//! The theme is `v5_theme` (Cinder's when unset). The colours are `v5_colours`: `own`, the theme's
//! own, or a palette's id. Unset, they are the palette v0.4 last used (`palette`), so nobody's
//! colours change on the way to v0.5.

use cinder_ui::look::{self, DataLook, Refused};
use cinder_ui::palette::{self, Palette};
use cinder_ui::theme::{Tokens, CINDER};
use std::path::Path;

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
        }
    }

    pub fn theme(&self, id: &str) -> Option<&DataLook> {
        self.themes.iter().find(|t| t.id == id)
    }

    pub fn palette(&self, id: &str) -> Option<&Palette> {
        self.palettes.iter().find(|p| p.id == id)
    }
}

/// A file read whole, refused when it is a link or larger than a theme or palette ever is.
fn read_small(path: &Path, max: u64) -> Result<String, String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.file_type().is_symlink() {
        return Err("it is a link".into());
    }
    if m.len() > max {
        return Err(format!("{} bytes, far larger than it should be", m.len()));
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// Read `contents`'s `cinder_palettes/` and `cinder_themes/`. A folder that is missing is empty.
pub fn read(contents: &Path) -> Looks {
    let mut l = Looks::builtin();
    let dir = contents.join(palette::DIR_NAME);
    let files: Vec<(String, Result<String, String>)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            palette::palette_stem(&name)?;
            let body = read_small(&e.path(), palette::MAX_BYTES);
            Some((name, body))
        })
        .collect();
    let (own, skipped) = palette::load_files(files);
    for p in own {
        l.palettes.retain(|b| b.id != p.id);
        l.palettes.push(p);
    }
    l.palettes.sort_by(|a, b| a.name.cmp(&b.name));
    l.skipped = skipped;
    let dir = contents.join(look::DIR_NAME);
    let dirs: Vec<(String, Result<String, String>)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let ty = e.file_type().ok()?;
            if id.starts_with('.') || !(ty.is_dir() || ty.is_symlink()) {
                return None;
            }
            let body = if ty.is_symlink() {
                Err("the folder is a link".to_string())
            } else {
                read_small(&e.path().join(look::FILE_NAME), look::MAX_BYTES)
            };
            Some((id, body))
        })
        .collect();
    let (ok, refused) = look::load_folder(dirs);
    l.themes.extend(ok);
    l.refused = refused;
    l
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
    match (&t.colours, t.palette.as_deref()) {
        (Some(c), _) => (*c, None),
        (None, Some(id)) if id != palette::BUILTIN_ID => match l.palette(id) {
            Some(p) => (p.tokens, None),
            None => (CINDER, Some(id.to_string())),
        },
        _ => (CINDER, None),
    }
}

/// `theme` and `colours` as stored (`own`, or a palette's id).
pub fn resolve(l: &Looks, theme: &str, colours: &str) -> Chosen {
    let look = l.theme(theme).cloned().unwrap_or_default();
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
    fn no_folders_is_the_built_ins() {
        let d = std::env::temp_dir().join(format!("app5-looks-none-{}", std::process::id()));
        let l = read(&d);
        assert_eq!(l, Looks::builtin());
        write_verdicts(&d, &l);
        assert!(!d.exists(), "nothing is made where there was nothing");
    }
}
