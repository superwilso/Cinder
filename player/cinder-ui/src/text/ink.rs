//! How far a run of text really reaches from its baseline, for layouts that must not touch.
use super::{FontSet, TextStyle};

impl FontSet {
    /// `(up, down)`: the most pixels `s` inks above and below its baseline in `st` (the tallest
    /// accent or stacked mark, the deepest descender), as `draw` rasterises it.
    pub fn ink_reach(&self, s: &str, st: &TextStyle) -> (i32, i32) {
        #[cfg(feature = "scripts")]
        if let Some(line) = self.shaper.line(s, st.weight) {
            return super::shape::ink_reach(self, &line, st);
        }
        let size = super::scaled(st.size);
        s.chars().fold((0, 0), |(up, down), ch| {
            let (m, _) = self.glyph(st.fam, st.weight, ch, size);
            if m.height == 0 {
                return (up, down);
            }
            (up.max(m.height as i32 + m.ymin), down.max(-m.ymin).max(0))
        })
    }
}
