//! The contract for the Places grid (`sheet5::grid`): every tile and row 56 px or more each way, none on another (the 8 px gap
//! between them is a constant, so they cannot overlap).

use crate::sizes::Sizes;

/// Every reason `s` breaks this screen's contract, appended to `errs`.
pub(super) fn check(s: &Sizes, errs: &mut Vec<String>) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let g = &s.places[i];
        for (key, w, h) in [
            ("tiles", g.tile_w(), g.tile_h),
            ("list", g.list_w(), g.list_h.unwrap_or(56)),
        ] {
            if w < 56 || h < 56 {
                errs.push(format!(
                    "`layout.{size}.places.{key}`: a {w} × {h} px {} is under 56 px; 56 or more each way",
                    if key == "tiles" { "tile" } else { "row" }
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(lines: &[(&str, &str)]) -> Result<Sizes, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            s.set_layout(k, v)?;
        }
        Ok(s)
    }

    fn errs(s: &Sizes) -> Vec<String> {
        let mut e = Vec::new();
        check(s, &mut e);
        e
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
        // Too small or too many columns never load, so the contract has nothing to refuse.
        assert!(with(&[("big.places.tiles", "6 h50")]).is_err());
        assert!(with(&[("big.places.tiles", "6 cols 4")]).is_err());
    }
}
