//! Theme variations (`docs/STYLES.md`): a `theme.conf` with `variation.of = <folder>` starts from
//! that theme's lines and puts its own over them, key by key, before anything is read. So the
//! limits, the contract and the warnings judge the finished theme, and a variation is only what
//! differs. `variation.whole = yes` takes nothing and only shares the base's tile, so it needs no
//! base to load.

use super::wear::{key, replaced};
use super::{bundle, uncomment, DataLook, Refused, BUILTIN, FILE_NAME, MAX_BYTES};
use std::path::Path;

/// A base's lines a variation never takes (nor its `variation.` ones): they say which theme it is,
/// not how it looks.
const OWN: [&str; 4] = ["name", "about", "author", "version"];

/// The `theme.conf` of the theme folder a name stands for, among those on the drive.
type Find<'a> = &'a dyn Fn(&str) -> Option<Result<String, String>>;

/// The value `body` gives `k`.
pub(super) fn value<'a>(body: &'a str, k: &str) -> Option<&'a str> {
    let l = body.lines().find(|l| key(l) == Some(k))?;
    Some(uncomment(l.trim()).split_once('=')?.1.trim())
}

/// Theme folder `id` under `root`, when there is one.
pub(super) fn on_drive(root: &Path, id: &str) -> Option<Result<String, String>> {
    let dir = root.join(id);
    let m = std::fs::symlink_metadata(&dir).ok()?;
    if m.file_type().is_symlink() {
        return Some(Err("the folder is a link".into()));
    }
    m.is_dir()
        .then(|| super::read_small(&dir.join(FILE_NAME), MAX_BYTES))
}

fn did_not_load(of: &str) -> String {
    format!("it starts from `{of}`, which did not load")
}

/// A `theme.conf` ready to be read: a variation's is its base's lines that it keeps, with its own of
/// the same key in their places and the rest after them.
pub struct Laid {
    pub text: String,
    /// The base, when its lines had to be left out of `text` for the reader to take it.
    of: Option<String>,
    /// For each line of `text`: whether it is the base's, and its number in the file it is from.
    from: Vec<(bool, usize)>,
}

impl Laid {
    /// `d`, read from `text`: say what it starts from, and name the base in its lines' problems.
    pub fn finish(&self, d: &mut DataLook, errs: &mut [String]) {
        let Some(of) = &self.of else {
            return;
        };
        d.of = Some(of.clone());
        // What only the pictures can tell is said later: keep where each skin was written.
        for s in d.skins.iter_mut().flatten() {
            if let Some(&(base, line)) = s.line.checked_sub(1).and_then(|i| self.from.get(i)) {
                (s.line, s.of) = (line, base.then(|| of.clone()));
            }
        }
        for e in errs {
            let (head, rest) = match e.strip_prefix("colours: ") {
                Some(r) => ("colours: ", r),
                None => ("", e.as_str()),
            };
            let Some((n, rest)) = rest.strip_prefix("line ").and_then(|r| r.split_once(':')) else {
                continue;
            };
            let n: usize = n.parse().unwrap_or(0);
            if let Some(&(base, line)) = n.checked_sub(1).and_then(|i| self.from.get(i)) {
                let file = if base {
                    format!("in {of}: ")
                } else {
                    String::new()
                };
                *e = format!("{file}{head}line {line}:{rest}");
            }
        }
    }
}

/// `body` over its base when it is a variation: a built-in's, then `drive`'s, then the bundle's.
fn lay_with(body: &str, drive: Find) -> Result<Laid, String> {
    let as_it_is = Laid {
        text: body.to_string(),
        of: None,
        from: Vec::new(),
    };
    let Some(of) = value(body, "variation.of") else {
        return Ok(as_it_is);
    };
    // Before it goes into a path.
    if !crate::palette::valid_id(of) {
        return Err(format!(
            "`variation.of = {of}`: name the folder of the theme it starts from"
        ));
    }
    // A whole theme takes nothing: the reader knows what to do with its lines, and [`families`]
    // gives it the base's tile when the base is there.
    if value(body, "variation.whole") == Some("yes") {
        return Ok(as_it_is);
    }
    let builtin = BUILTIN
        .iter()
        .find(|b| b.0 == of)
        .map(|b| Ok(b.1.to_string()));
    let base = builtin
        .or_else(|| drive(of))
        .or_else(|| bundle::conf(of).map(Ok))
        .ok_or_else(|| format!("it starts from `{of}`, which is not on the player"))?
        .map_err(|_| did_not_load(of))?;
    if value(&base, "variation.of").is_some() {
        return Err(format!(
            "it starts from `{of}`, which is a variation itself: name the theme that one starts from"
        ));
    }
    if !DataLook::parse_lenient(of, &base).1.is_empty() {
        return Err(did_not_load(of));
    }
    let theirs: Vec<&str> = body.lines().filter_map(key).collect();
    let bases: Vec<&str> = base.lines().filter_map(key).collect();
    let default = |l: &str| key(l).is_some_and(|k| value(l, k) == Some("default"));
    // The variation's lines, until each is placed. `variation.of` and a `default` have done their
    // work once the base's lines are chosen.
    let mut mine: Vec<Option<(usize, &str)>> = (body.lines().enumerate())
        .map(|(i, l)| (key(l) != Some("variation.of") && !default(l)).then_some((i + 1, l)))
        .collect();
    let (mut text, mut from) = (String::new(), Vec::new());
    let mut put = |l: &str, base: bool, n: usize| {
        text.push_str(l);
        text.push('\n');
        from.push((base, n));
    };
    for (i, l) in base.lines().enumerate() {
        let Some(k) = key(l) else { continue };
        if OWN.contains(&k) || k.starts_with("variation.") {
            continue;
        }
        // Its own line of a key stands where the base's did, as some lines move what an earlier one
        // placed (`rail` moves `times`).
        if theirs.contains(&k) {
            let same = |m: &&mut Option<(usize, &str)>| m.is_some_and(|m| key(m.1) == Some(k));
            if let Some((n, l)) = mine.iter_mut().find(same).and_then(Option::take) {
                put(l, false, n);
            }
            continue;
        }
        if replaced(k, &theirs) {
            continue;
        }
        let mut lines = vec![l.to_string()];
        // One size of an `all` line back to Cinder's: the other two keep the base's.
        if let Some(slot) = k.strip_prefix("layout.all.") {
            let sizes = ["big", "crop", "huge"].map(|s| format!("layout.{s}.{slot}"));
            if body
                .lines()
                .any(|c| default(c) && key(c).is_some_and(|k| sizes.iter().any(|s| s == k)))
            {
                let v = value(l, k).unwrap_or_default();
                // Not a size either file has its own line for: the key would be there twice.
                let own =
                    |s: &&String| !theirs.contains(&s.as_str()) && !bases.contains(&s.as_str());
                lines = (sizes.iter().filter(own))
                    .map(|s| format!("{s} = {v}"))
                    .collect();
            }
        }
        for l in lines {
            put(&l, true, i + 1);
        }
    }
    for (n, l) in mine.into_iter().flatten() {
        put(l, false, n);
    }
    Ok(Laid {
        text,
        of: Some(of.to_string()),
        from,
    })
}

/// The text a variation is read as, its base's text in hand (the themes website, which has no drive).
pub fn lay_over(body: &str, base: &str) -> Result<String, String> {
    lay_with(body, &|_| Some(Ok(base.to_string()))).map(|l| l.text)
}

/// [`lay_with`] the drive's theme folder `root` (none for a theme of the bundle).
pub fn lay_in(body: &str, root: Option<&Path>) -> Result<Laid, String> {
    lay_with(body, &|id| on_drive(root?, id))
}

fn read(id: &str, laid: Result<Laid, String>) -> Result<DataLook, Vec<String>> {
    let laid = laid.map_err(|e| vec![e])?;
    let (mut d, mut errs) = DataLook::parse_lenient(id, &laid.text);
    laid.finish(&mut d, &mut errs);
    match errs.is_empty() {
        true => Ok(d),
        false => Err(errs),
    }
}

/// [`DataLook::parse`] for a theme folder, which may be a variation of one beside it in `root`.
pub fn parse_in(id: &str, body: &str, root: Option<&Path>) -> Result<DataLook, Vec<String>> {
    read(id, lay_in(body, root))
}

/// [`parse_in`] while the folders are being read, their texts in hand.
pub(super) fn parse_among(
    id: &str,
    body: &str,
    dirs: &[(String, Result<String, String>)],
) -> Result<DataLook, Vec<String>> {
    let find = |of: &str| dirs.iter().find(|d| d.0 == of).map(|d| d.1.clone());
    read(id, lay_with(body, &find))
}

/// The variations among `themes` that need their base, each with its folder, for [`orphans`].
pub(super) fn bases(themes: &[DataLook]) -> Vec<(String, String)> {
    (themes.iter())
        .filter(|d| !d.whole)
        .filter_map(|d| Some((d.id.clone(), d.of.clone()?)))
        .collect()
}

/// A variation whose base folder is refused (for its pictures, or as one too many) is refused too,
/// for that and nothing else.
pub(super) fn orphans(ok: &mut Vec<DataLook>, bad: &mut Vec<Refused>, of: &[(String, String)]) {
    // A folder named as a built-in is refused, and the built-in is still there.
    let gone: Vec<String> = (bad.iter().map(|r| r.id.clone()))
        .filter(|id| !BUILTIN.iter().any(|b| b.0 == id))
        .collect();
    for (id, base) in of.iter().filter(|o| gone.contains(&o.1)) {
        let name = if let Some(i) = ok.iter().position(|d| &d.id == id) {
            ok.remove(i).name
        } else if let Some(i) = bad.iter().position(|r| &r.id == id) {
            bad.remove(i).name
        } else {
            continue;
        };
        bad.push(Refused {
            id: id.clone(),
            name,
            problems: vec![did_not_load(base)],
        });
    }
}

/// The themes as tiles, by their place in `themes`: each with its variations, itself first. The
/// tiles are in the themes' own order.
pub fn families(themes: &[DataLook]) -> Vec<Vec<usize>> {
    // A whole one whose base is not there, or is a variation itself, has a tile of its own.
    let of = |i: usize| {
        let d = &themes[i];
        let base = |of: &&String| themes.iter().any(|b| b.id == **of && b.of.is_none());
        d.of.as_ref()
            .filter(|of| !d.whole || base(of))
            .unwrap_or(&d.id)
    };
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in 0..themes.len() {
        match out.iter_mut().find(|f| of(f[0]) == of(i)) {
            Some(f) => f.push(i),
            None => out.push(vec![i]),
        }
    }
    for f in &mut out {
        f.sort_by_key(|&i| themes[i].of.is_some());
    }
    out.sort_by_key(|f| f[0]);
    out
}

/// A family's name on its tile and over its sheet.
pub fn group_name<'a>(themes: &'a [DataLook], family: &[usize]) -> &'a str {
    let first = &themes[family[0]];
    match &first.group {
        Some(g) if family.len() > 1 => g,
        _ => &first.name,
    }
}

/// A member's name in its family's sheet; `base` is the family's first.
pub fn short_name<'a>(d: &'a DataLook, base: &DataLook) -> &'a str {
    match &d.variation {
        Some(n) => n,
        None if d.of.is_none() => crate::i18n::text("Normal"),
        None => (d.name.strip_prefix(&base.name))
            .and_then(|rest| rest.strip_prefix(' '))
            .map(str::trim)
            .filter(|rest| !rest.is_empty())
            .unwrap_or(&d.name),
    }
}

#[cfg(test)]
mod tests;
