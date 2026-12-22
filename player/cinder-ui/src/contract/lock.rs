//! The contract for the lock screen's slots (`lock5::slots`): every shown part on the screen,
//! none under the status bar, none on another; the hint is always shown.

use super::Report;
use crate::sizes::Sizes;

/// What `s` does on this screen that is refused or unusual, added to `out`.
pub(super) fn check(s: &Sizes, out: &mut Report) {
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
            let key = format!("layout.{size}.lock.{name}");
            let top = crate::chrome::BAR5_H;
            if x < 0 || y < 0 || x + w > crate::canvas::W as i32 || y + h > crate::canvas::H as i32
            {
                let why = format!("at {ax},{ay} runs off the screen");
                out.refuse(&key, name, size, why);
            } else if y < top {
                let why = format!("at {ax},{ay} sits under the status bar");
                out.warn(&key, name, size, why);
            }
            // A 2 px allowance, like Now Playing's.
            let hit = shown[..n].iter().find(|&&(_, (a, b, c, d), _)| {
                x < a + c - 2 && a < x + w - 2 && y < b + d - 2 && b < y + h - 2
            });
            if let Some((other, ..)) = hit {
                let why = format!("at {ax},{ay} overlaps the {other}");
                out.warn(&key, name, size, why);
            }
        }
        // The theme's own lines may lie on anything but the words that say how to unlock, and a
        // seek bar on no words at all: it strikes them through.
        let (hx, hy, hw, hh) = (l.hint.0 - 130, l.hint.1 - 13, 260, 17);
        for p in s.lock_decor[i].spots() {
            let (x, y, w, h) = p.rect;
            let on = x < hx + hw && hx < x + w && y < hy + hh - 2 && hy < y + h - 2;
            if on && !crate::decor::BOXES.contains(&p.slot) {
                let key = format!("layout.{size}.lock.{}", p.slot);
                let why = "lies on the line that says how to unlock".to_string();
                out.warn(&key, p.slot, size, why);
            }
            let struck = shown.iter().find(|&&(name, (a, b, c, d), _)| {
                let over = x < a + c && a < x + w && y < b + d - 2 && b < y + h - 2;
                over && !matches!(name, "cover" | "hint")
            });
            if let (Some((name, ..)), true) = (struck, crate::decor::BARS.contains(&p.slot)) {
                let key = format!("layout.{size}.lock.{}", p.slot);
                out.warn(
                    &key,
                    p.slot,
                    size,
                    format!("the seek bar lies on the {name}"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::contract::report;
    use crate::sizes::Sizes;

    fn lock(lines: &[(&str, &str)]) -> Result<Vec<String>, String> {
        let mut s = Sizes::default();
        for (k, v) in lines {
            assert!(s.set_layout(&format!("big.lock.{k}"), v)?);
        }
        // Every finding, refused or not, as `level key: text`.
        Ok(report(&s)
            .marks
            .iter()
            .filter(|m| m.key.contains(".lock."))
            .map(|m| format!("{}: `{}`: {}", m.level.word(), m.key, m.text))
            .collect())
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
            "warning: `layout.big.lock.title`: at 100,590 overlaps the cover"
        );
        let e = lock(&[("date", "240,50 align center")]).unwrap();
        assert!(
            e[0].starts_with("warning: `layout.big.lock.date`") && e[0].contains("status bar"),
            "{e:?}"
        );
        // Off the panel is still refused.
        let e = lock(&[
            ("cover", "480x300 @ 0,172"),
            ("title", "100,799 w300 size 60"),
        ])
        .unwrap();
        assert!(e.iter().any(|e| e.starts_with("refused:")), "{e:?}");
        let e = lock(&[("bar.1", "24,742 432x50")]).unwrap();
        assert!(e.len() == 1 && e[0].contains("how to unlock"), "{e:?}");
        assert_eq!(lock(&[("bar.1", "24,742 432x20")]).unwrap().len(), 0);
        let date = ("date", "240,756 size 20 align center");
        let e = lock(&[date, ("bar.1", "24,742 432x20")]).unwrap();
        assert!(e.len() == 1 && e[0].contains("lies on the date"), "{e:?}");
        let e = lock(&[("hint", "none")]).unwrap_err();
        assert!(e.contains("cannot be `none`"), "{e}");
    }
}
