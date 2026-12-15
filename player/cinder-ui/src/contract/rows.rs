//! The contract for song rows' slots (`rows5`): the cover fits the row, and the title keeps a third
//! of the row's width after the cover, time and •••, even beside the A–Z rail. The row's 56 px is
//! the library table's check; the ••• cell's 44 or more is a constant checked where it is set.

use super::Report;
use crate::canvas::W;
use crate::sizes::Sizes;

/// What a time ("12:34") takes at the right, with its gap.
const TIME_W: i32 = 60;

/// What `s` does on this screen that is unusual, added to `out`: these are warnings, the row
/// still draws.
pub(super) fn check(s: &Sizes, out: &mut Report) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let (g, sl) = (&s.library[i], &s.rows[i]);
        if sl.cover != crate::parts5::ret::Side::Hidden && g.cover > g.row_h {
            let why = format!("{} px is taller than the row ({} px)", g.cover, g.row_h);
            out.warn(&format!("layout.{size}.row.cover"), "row.cover", size, why);
        }
        let l = crate::rows5::lay(g, sl, (crate::lib5::SIDE, 0), true, false);
        let title = l.end - l.text - TIME_W;
        if title < W as i32 / 3 {
            let why = format!(
                "the title gets {title} px beside the cover, time and •••; {} or more",
                W as i32 / 3
            );
            out.warn(&format!("layout.{size}.row"), "row", size, why);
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
        let mut out = Report::default();
        check(&laid_out(lines).unwrap(), &mut out);
        out.warnings().join("\n")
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
        let mut out = Report::default();
        check(&cut, &mut out);
        assert!(
            out.warnings()
                .join("")
                .contains("64 px is taller than the row"),
            "{out:?}"
        );
        assert!(out.problems().is_empty(), "taste is a warning: {out:?}");
        assert!(laid_out(&[("big.row.more", "none")]).is_ok());
    }
}
