//! A skin or a tape laid over a theme (`docs/THEME_PICTURES.md`, "A skin or a tape from the drive"):
//! its lines go into the theme's text before that is read, so it can do nothing a theme can't.

use super::import::Import;
use super::DataLook;
use crate::scene::parse::LIST_INKS;
use crate::scene::sheets::{name_ok, SheetDef, MOST_PIXELS};
use std::sync::Arc;

impl DataLook {
    /// `parse_lenient` of `theme.conf` wearing `import`.
    pub fn worn(id: &str, body: &str, import: &Import) -> (DataLook, Vec<String>) {
        let mut errs = Vec::new();
        let mut sheets = Vec::new();
        let mut held = 0usize;
        for (name, sheet) in &import.sheets {
            held = held.saturating_add(sheet.px.len());
            if !name_ok(name) || held > MOST_PIXELS {
                errs.push(format!(
                    "sheet `{name}` of the skin is too big or badly named"
                ));
                continue;
            }
            sheets.push(SheetDef {
                name: name.clone(),
                file: None,
                cells: None,
                px: Some(Arc::new(sheet.clone())),
            });
        }
        let (d, more) = DataLook::parse_with(id, &lay(body, import), sheets);
        errs.extend(more);
        (d, errs)
    }
}

/// The theme's text as it is read wearing `import` (the themes website writes it out as a theme of its own).
pub fn worn_text(theme: &str, import: &Import) -> String {
    lay(theme, import)
}

/// A line's key; none for a comment or a line without `=`.
pub(super) fn key(l: &str) -> Option<&str> {
    let l = l.trim();
    (!l.starts_with('#'))
        .then(|| l.split_once('='))
        .flatten()
        .map(|(k, _)| k.trim())
}

/// Whether a line of key `k` gives way to lines of the keys `theirs`, laid over it: the same key,
/// or an `all` line of theirs for a part `k` places at one size.
pub(super) fn replaced(k: &str, theirs: &[&str]) -> bool {
    let one = (k.strip_prefix("layout."))
        .and_then(|rest| rest.split_once('.'))
        .filter(|(size, _)| *size != "all");
    theirs.contains(&k)
        || one.is_some_and(|(_, slot)| {
            theirs
                .iter()
                .any(|t| t.strip_prefix("layout.all.") == Some(slot))
        })
}

/// The theme's text with the lines `import` replaces emptied (so line numbers hold) and the
/// import's after it.
fn lay(theme: &str, import: &Import) -> String {
    let theirs: Vec<&str> = import.lines.lines().filter_map(key).collect();
    let dropped = |k: &str| replaced(k, &theirs) || (import.whole && k.starts_with("layout."));
    let mut out = String::new();
    for l in theme.lines() {
        if !key(l).is_some_and(dropped) {
            match painted(l, &import.colours) {
                Some(l) => out.push_str(&l),
                None => out.push_str(l),
            }
        }
        out.push('\n');
    }
    out.push_str(&import.lines);
    out
}

/// The theme's `viz` or `list` line with the skin's colours in place of its own.
fn painted(l: &str, colours: &[(&str, String)]) -> Option<String> {
    let (key, v) = super::uncomment(l.trim()).split_once('=')?;
    let slot = key.trim().strip_prefix("layout.")?.split_once('.')?.1;
    let (_, skin) = colours.iter().find(|c| c.0 == slot)?;
    if v.trim() == "none" {
        return None;
    }
    let mut kept = Vec::new();
    let mut words = v.split_whitespace();
    while let Some(w) = words.next() {
        match (slot, w) {
            // `viz`'s colours are its last words; `list` has one after each name.
            ("viz", "colours") => break,
            ("list", w) if LIST_INKS.contains(&w) => drop(words.next()),
            _ => kept.push(w),
        }
    }
    let lead = if slot == "viz" { "colours " } else { "" };
    Some(format!("{key}= {} {lead}{skin}", kept.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::import::Sheet;

    #[test]
    fn an_import_wins_over_the_theme_it_is_laid_on() {
        let theme = "format = 2\nsheet.pics = pics.png\n\
            layout.big.pic.1 = 0,0 10x10 sheet pics\nlayout.all.pic.2 = 0,0 10x10 disc\n";
        let red = Sheet {
            w: 4,
            h: 4,
            px: vec![0xffff_0000; 16],
        };
        let mut import = Import {
            lines: "layout.all.pic.1 = 5,5 20x20 sheet pics".into(),
            whole: false,
            sheets: vec![("pics".into(), red.clone())],
            colours: Vec::new(),
        };
        let (d, errs) = DataLook::worn("t", theme, &import);
        assert_eq!(errs, Vec::<String>::new());
        // The theme's own line for Big goes too, and the sheet is the import's: no file needed.
        for s in &d.sizes.scene {
            assert_eq!(s.pics[0].as_ref().map(|p| p.rect), Some((5, 5, 20, 20)));
            assert!(s.pics[1].is_some());
        }
        assert_eq!(d.sheets[0].px.as_deref(), Some(&red));
        assert_eq!(d.sheets[0].file, None);

        // `whole` drops every part of the theme's.
        import.whole = true;
        let (d, errs) = DataLook::worn("t", theme, &import);
        assert!(errs.is_empty(), "{errs:?}");
        assert!(d.sizes.scene[0].pics[1].is_none() && d.sizes.scene[0].pics[0].is_some());

        // A skin's sheet smaller than the theme's cuts is refused.
        import.lines = "layout.all.pic.1 = 5,5 20x20 sheet pics at 0,0 9x9".into();
        let (_, errs) = DataLook::worn("t", theme, &import);
        assert!(
            errs.iter().any(|e| e.contains("outside sheet pics")),
            "{errs:?}"
        );
    }
}
