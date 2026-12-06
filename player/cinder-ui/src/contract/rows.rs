//! The contract for song rows' slots (`rows5`): the cover fits the row, and the title keeps a third
//! of the row's width after the cover, time and •••, even beside the A–Z rail. The row's 56 px is
//! the library table's check; the ••• cell's 44 or more is a constant checked where it is set.

use crate::canvas::W;
use crate::sizes::Sizes;

/// What a time ("12:34") takes at the right, with its gap.
const TIME_W: i32 = 60;

/// Every reason `s` breaks this screen's contract, appended to `errs`.
pub(super) fn check(s: &Sizes, errs: &mut Vec<String>) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let (g, sl) = (&s.library[i], &s.rows[i]);
        if sl.cover != crate::parts5::ret::Side::Hidden && g.cover > g.row_h {
            errs.push(format!(
                "`layout.{size}.row.cover`: {} px is taller than the row ({} px)",
                g.cover, g.row_h
            ));
        }
        let l = crate::rows5::lay(g, sl, (crate::lib5::SIDE, crate::rail5::INSET), true, false);
        let title = l.end - l.text - TIME_W;
        if title < W as i32 / 3 {
            errs.push(format!(
                "`layout.{size}.row`: the title gets {title} px beside the cover, time and •••; {} or more",
                W as i32 / 3
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid_out(lines: &[(&str, &str)]) -> Result<Sizes, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            assert!(s.set_layout(k, v)?, "{k} is a slot");
        }
        Ok(s)
    }

    fn told(lines: &[(&str, &str)]) -> String {
        let mut errs = Vec::new();
        check(&laid_out(lines).unwrap(), &mut errs);
        errs.join("\n")
    }

    #[test]
    fn rows_keep_the_contract_or_are_told_why() {
        assert_eq!(told(&[]), "");
        let board = [
            ("big.row.cover", "none"),
            ("big.row.second", "artist · album"),
            ("big.row.time", "right"),
            ("big.row.more", "right"),
            ("big.row.playing", "bar"),
        ];
        assert_eq!(told(&board), "");
        let left = [
            ("big.row.cover", "left 64"),
            ("big.row.more", "left"),
            ("big.row.time", "right"),
        ];
        assert_eq!(told(&left), "");
        let e = laid_out(&[("big.row.cover", "left 120")]).unwrap_err();
        assert!(e.contains("outside 32 to"), "{e}");
        // A cover fitted to a tall row is refused once the row is cut down.
        let mut cut = laid_out(&[("big.row.cover", "left 64")]).unwrap();
        cut.set("library.big.row_h", "56").unwrap();
        let mut errs = Vec::new();
        check(&cut, &mut errs);
        assert!(
            errs.join("")
                .contains("`layout.big.row.cover`: 64 px is taller"),
            "{errs:?}"
        );
        let e = laid_out(&[("big.row.more", "none")]).unwrap_err();
        assert!(e.contains("needs hold-for-actions"), "{e}");
    }
}
