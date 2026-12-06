//! The contract for the lock screen's slots (`lock5::slots`): every shown part on the screen,
//! none under the status bar, none on another; the hint is always shown.

use crate::sizes::Sizes;

/// Every reason `s` breaks this screen's contract, appended to `errs`.
pub(super) fn check(s: &Sizes, errs: &mut Vec<String>) {
    for (i, size) in ["big", "huge"].iter().enumerate() {
        let g = &s.library[i];
        let l = crate::lock5::slots::layout(&s.lock[i], g.title_px, g.sub_px);
        let text =
            |name, p: Option<crate::lock5::slots::Placed>| p.map(|p| (name, p.rect(), (p.x, p.y)));
        let parts = [
            text("time", l.time),
            text("date", l.date),
            l.cover.map(|(x, y, w, h)| ("cover", (x, y, w, h), (x, y))),
            text("title", l.title),
            text("artist", l.artist),
            Some(("hint", (l.hint.0 - 216, l.hint.1 - 13, 432, 17), l.hint)),
        ];
        let shown: Vec<_> = parts.into_iter().flatten().collect();
        for (n, &(name, (x, y, w, h), (ax, ay))) in shown.iter().enumerate() {
            let key = format!("`layout.{size}.lock.{name}`");
            let top = crate::chrome::STATUS_H;
            if x < 0 || x + w > crate::canvas::W as i32 || y + h > crate::canvas::H as i32 {
                errs.push(format!("{key}: at {ax},{ay} runs off the screen"));
            } else if y < top {
                errs.push(format!("{key}: at {ax},{ay} sits under the status bar"));
            }
            // A 2 px allowance, like Now Playing's.
            let hit = shown[..n].iter().find(|&&(_, (a, b, c, d), _)| {
                x < a + c - 2 && a < x + w - 2 && y < b + d - 2 && b < y + h - 2
            });
            if let Some((other, ..)) = hit {
                errs.push(format!("{key}: at {ax},{ay} overlaps the {other}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::contract::check;
    use crate::sizes::Sizes;

    fn lock(lines: &[(&str, &str)]) -> Result<Vec<String>, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            assert!(s.set_layout(&format!("big.lock.{k}"), v)?);
        }
        Ok(check(&s))
    }

    #[test]
    fn cinder_s_lock_and_the_board_s_keep_the_contract() {
        assert_eq!(lock(&[]).unwrap(), Vec::<String>::new());
        let board = lock(&[
            ("date", "240,180 size 22 align center"),
            ("time", "240,330 size 140 align center"),
            ("cover", "160 @ 24,560"),
            ("title", "204,590 w252 size 26"),
            ("artist", "204,630 w252"),
            ("hint", "240,770"),
        ]);
        assert_eq!(board.unwrap(), Vec::<String>::new());
        let only = lock(&[
            ("time", "none"),
            ("date", "none"),
            ("title", "none"),
            ("artist", "none"),
            ("cover", "300 @ 90,200"),
        ]);
        assert_eq!(only.unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_lock_that_breaks_it_is_told_why() {
        let e = lock(&[("cover", "160 @ 24,560"), ("title", "100,590 w252")]).unwrap();
        assert_eq!(
            e[0],
            "`layout.big.lock.title`: at 100,590 overlaps the cover"
        );
        let e = lock(&[("date", "240,50 align center")]).unwrap();
        assert!(
            e[0].contains("`layout.big.lock.date`") && e[0].contains("status bar"),
            "{e:?}"
        );
        let e = lock(&[("hint", "none")]).unwrap_err();
        assert!(e.contains("cannot be `none`"), "{e}");
    }
}
