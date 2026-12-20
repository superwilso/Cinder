//! The words every screen's layout slots share (T4): `x,y`, `w<n>`, a range check, and one number
//! into a size table through its limits. Each screen's own parser (`np5::slots`, `lock5::slots`,
//! `parts5::ret`, `rows5`, `sheet5::grid`) builds on these, so a theme writes positions the same
//! way on every screen and a bad one is told the same way.

use crate::canvas::{H, W};
use crate::sizes::Table;

/// A box on the panel: x, y, width, height.
pub type Rect = (i32, i32, i32, i32);

/// How the editor changes a part (`docs`: FORMAT.md, v3): `Free` by dragging, `Words` through the
/// controls of its `fields`, `Style` through the ordinary key's own control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Edit {
    #[default]
    Free,
    Words,
    Style,
}

impl Edit {
    pub fn word(self) -> &'static str {
        match self {
            Edit::Free => "free",
            Edit::Words => "words",
            Edit::Style => "style",
        }
    }
}

/// One control of a `Words` part: a word out of `options`, a whole number `lo` to `hi`, or `lo` to
/// `hi` of `options`, each once, in order. A choice whose value is in `alone` makes the whole line
/// that word.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Choice {
        id: &'static str,
        label: &'static str,
        options: &'static [&'static str],
        value: &'static str,
        alone: &'static [&'static str],
    },
    Whole {
        id: &'static str,
        label: &'static str,
        lo: i32,
        hi: i32,
        value: i32,
    },
    List {
        id: &'static str,
        label: &'static str,
        options: &'static [&'static str],
        lo: usize,
        hi: usize,
        value: Vec<&'static str>,
    },
}

impl Field {
    pub fn id(&self) -> &'static str {
        match self {
            Field::Choice { id, .. } | Field::Whole { id, .. } | Field::List { id, .. } => id,
        }
    }

    /// The value as a line writes it.
    pub fn text(&self) -> String {
        match self {
            Field::Choice { value, .. } => value.to_string(),
            Field::Whole { value, .. } => value.to_string(),
            Field::List { value, .. } => value.join(", "),
        }
    }
}

/// `form` with each `{id}` replaced by its field's value; or, when a choice stands at one of its
/// `alone` words, that word and nothing else.
pub fn fill(form: &str, fields: &[Field]) -> String {
    for f in fields {
        if let Field::Choice { value, alone, .. } = f {
            if alone.contains(value) {
                return value.to_string();
            }
        }
    }
    fields.iter().fold(form.to_string(), |line, f| {
        line.replace(&format!("{{{}}}", f.id()), &f.text())
    })
}

/// A part a `layout.` line places (or a style key): its slot, the box it fills and the line that
/// puts it there now. A `Words` part also has the boxes of its repeats (`also`, the other rows),
/// its line as a `form` and the controls (`fields`) that fill it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Spot {
    pub slot: &'static str,
    pub rect: Rect,
    pub value: String,
    pub edit: Edit,
    pub also: Vec<Rect>,
    pub form: String,
    pub fields: Vec<Field>,
}

/// `x,y` as two whole numbers.
pub(crate) fn pair(s: &str) -> Option<(i32, i32)> {
    let (a, b) = s.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

pub(crate) fn within(v: i32, lo: i32, hi: i32, what: &str) -> Result<i32, String> {
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{what} {v} is outside {lo} to {hi}"))
    }
}

/// `x,y` on the panel.
pub(crate) fn at(s: Option<&str>, want: &str) -> Result<(i32, i32), String> {
    let (x, y) = s.and_then(pair).ok_or_else(|| format!("wants {want}"))?;
    Ok((within(x, 0, W as i32, "x")?, within(y, 0, H as i32, "y")?))
}

/// `w368`: a width that keeps `x + w` on the panel.
pub(crate) fn width(s: Option<&str>, x: i32, want: &str) -> Result<i32, String> {
    let w = s
        .and_then(|s| s.strip_prefix('w'))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("wants {want}"))?;
    within(w, 44, W as i32 - x, "width")
}

/// One number into a size table, through its limits.
pub(crate) fn put<G: Table>(g: &mut G, field: &str, v: impl ToString) -> Result<(), String> {
    g.set(field, &v.to_string())
        .map_err(|e| format!("moves `{field}` out of range: {e}"))
}

/// The end of a line: anything left is a word the slot does not know.
pub(crate) fn done<'a>(rest: &mut impl Iterator<Item = &'a str>) -> Result<(), String> {
    match rest.next() {
        Some(x) => Err(format!("does not know `{x}`")),
        None => Ok(()),
    }
}

/// A screen with no slots built for `part` yet.
pub(crate) fn not_yet(part: &str) -> Result<(), String> {
    Err(format!("has no slot `{part}` yet"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_widths_read_and_refuse() {
        assert_eq!(at(Some("24,52"), "x,y"), Ok((24, 52)));
        assert!(at(Some("24"), "x,y").is_err());
        assert!(at(Some("500,10"), "x,y").unwrap_err().contains("outside"));
        assert_eq!(width(Some("w432"), 24, "w"), Ok(432));
        assert!(width(Some("w460"), 24, "w").is_err());
        assert!(done(&mut ["x"].into_iter()).unwrap_err().contains("`x`"));
    }
}
