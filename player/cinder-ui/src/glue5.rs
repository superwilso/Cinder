//! The bracket that shows songs kept together ("Keep with next"): a thin accent line in a row's
//! left margin that runs from the first song of a run to the last, with a short foot at each end,
//! so a run reads as one piece in a list. Drawn row by row, so a scrolled list needs no layout.

use crate::canvas::Canvas;
use crate::theme::Theme;
use crate::widgets::fill_rect;

const LINE: i32 = 3;
const FOOT: i32 = 8;

/// One row's piece of a bracket at `x`: `above` is true when the row is kept with the one before
/// it, `below` when kept with the one after. A row in neither draws nothing.
pub fn bracket(c: &mut Canvas, t: &Theme, x: i32, y: i32, h: i32, above: bool, below: bool) {
    if !above && !below {
        return;
    }
    let mid = y + h / 2;
    let (top, bot) = (
        if above { y } else { mid - 1 },
        if below { y + h } else { mid + 2 },
    );
    fill_rect(c, x, top, LINE, bot - top, t.acc);
    // A foot where the run starts and where it ends.
    if !above || !below {
        fill_rect(c, x, mid - 1, FOOT, LINE, t.acc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run's first row draws from its middle down, the next ones the whole row, the last down
    /// to its middle; a row in no run draws nothing.
    #[test]
    fn a_bracket_runs_from_the_first_row_to_the_last() {
        let t = Theme::day();
        let col = |c: &Canvas, y: i32| {
            let row = y as usize * crate::canvas::W;
            c.buf[row + 1] != c.buf[row + 300]
        };
        let mut c = Canvas::new();
        c.fill(t.bg);
        bracket(&mut c, &t, 0, 0, 88, false, true);
        bracket(&mut c, &t, 0, 88, 88, true, true);
        bracket(&mut c, &t, 0, 176, 88, true, false);
        bracket(&mut c, &t, 0, 264, 88, false, false);
        assert!(!col(&c, 10) && col(&c, 60) && col(&c, 100) && col(&c, 170));
        assert!(col(&c, 190) && !col(&c, 250));
        assert!(!col(&c, 300));
    }
}
