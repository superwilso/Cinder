//! The contract for the Places grid (`sheet5::grid`): every tile and row 56 px or more each way, none on another (the gap
//! between them is never negative, so they cannot overlap), and a tile tall enough for what is on it.

use super::Report;
use crate::sizes::Sizes;

/// What `s` does on this screen that is unusual, added to `out`.
pub(super) fn check(s: &Sizes, out: &mut Report) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let g = &s.places[i];
        for (key, w, h) in [
            ("tiles", g.tile_w(), g.tile_h),
            ("list", g.list_w(), g.list_h.unwrap_or(56)),
        ] {
            if w < 56 || h < 56 {
                let why = format!(
                    "a {w} × {h} px {} is under 56 px; 56 or more each way",
                    if key == "tiles" { "tile" } else { "row" }
                );
                out.warn(&format!("layout.{size}.places.{key}"), "places", size, why);
            }
        }
        let below = crate::sheet5::places_below(g, crate::preview::places_tiles().len());
        if below > 0 {
            let why = format!(
                "{below} of the places start under the edge of the screen; scrolling Places reaches them"
            );
            let slot = if g.tiles > 0 { "tiles" } else { "list" };
            out.warn(&format!("layout.{size}.places.{slot}"), "places", size, why);
        }
        let (h, needs) = (g.tile_h, g.tile_needs());
        if g.tiles > 0 && h < needs {
            let why = format!("a tile's icon and words need {needs} px; it is {h} px tall");
            out.warn(&format!("layout.{size}.places.tiles"), "places", size, why);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Mark;

    fn with(lines: &[(&str, &str)]) -> Result<Sizes, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            s.set_layout(k, v)?;
        }
        Ok(s)
    }

    fn errs(s: &Sizes) -> Vec<Mark> {
        let mut e = Report::default();
        check(s, &mut e);
        e.marks
    }

    #[test]
    fn places_slots_keep_the_contract() {
        assert!(errs(&Sizes::default()).is_empty());
        for lines in [
            vec![
                ("big.places.tiles", "9 cols 3 h104 icon top sub none"),
                ("big.places.list", "cols 1 h64"),
            ],
            vec![
                ("huge.places.tiles", "0"),
                ("huge.places.list", "cols 2 h56"),
            ],
        ] {
            assert!(errs(&with(&lines).unwrap()).is_empty(), "{lines:?}");
        }
        // A tile its own icon and words do not fit.
        let e = errs(&with(&[("big.places.tiles", "6 h72 iconsize 60")]).unwrap());
        assert_eq!(e.len(), 1);
        // Too small or too many columns never load, so the contract has nothing to refuse.
        let e = errs(&with(&[("big.places.tiles", "9 cols 2 h160")]).unwrap());
        assert!(
            e.iter().any(|m| m.text.contains("scrolling Places")),
            "{e:?}"
        );
        assert!(with(&[("big.places.tiles", "6 h50")]).is_err());
        assert!(with(&[("big.places.tiles", "6 cols 4")]).is_err());
    }
}
