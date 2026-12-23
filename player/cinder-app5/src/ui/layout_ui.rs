//! The Library's Layout sheet (the square beside Search): List, Compact or Grid, and how many
//! covers across. Each view keeps its own, saved as `v5_layout` (v0.4's `lib_views` read first).

use super::*;
use crate::settings;
use cinder_ui::lib5::Layout;
use cinder_ui::set5::{self, Kind, Row, SetHit};

const LAYOUTS: [Layout; 3] = [Layout::List, Layout::Compact, Layout::Grid];

/// The sheet's rows for the view showing: Across only while it is a grid.
pub(super) fn layout_rows(st: &lib5::State) -> Vec<Row> {
    let text = |w: &str| cinder_ui::i18n::text(w).to_string();
    let at = LAYOUTS.iter().position(|l| *l == st.layout).unwrap_or(0);
    // Folders has no covers to grid.
    let names = [text("List"), text("Compact"), text("Grid")];
    let n = if st.view == View::Folders { 2 } else { 3 };
    let mut rows = vec![Row {
        label: text("Show as"),
        sub: String::new(),
        kind: Kind::Pick(names[..n].into(), at.min(n - 1)),
    }];
    if st.layout == Layout::Grid {
        rows.push(Row {
            label: text("Across"),
            sub: String::new(),
            kind: Kind::Pick(
                (1..=5).map(|n: u8| n.to_string()).collect(),
                st.across.clamp(1, 5) as usize - 1,
            ),
        });
    }
    rows
}

pub(super) fn draw_layout(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, st: &lib5::State) {
    let rows = layout_rows(st);
    let l = set5::lay_tight(f, t, size, &rows);
    let kicker = st.view.name().to_uppercase();
    let head = (&*kicker, cinder_ui::i18n::text("Layout"), "Done");
    sheet5::rows(c, t, f, size, head, &rows, &l);
}

impl Ui {
    pub(super) fn tap_layout(&mut self, x: i32, y: i32) {
        let rows = layout_rows(&self.lib);
        let l = set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
        match sheet5::rows_hit(&rows, &l, x, y) {
            None => self.sheet = None,
            Some(Some(SetHit::Opt(0, k))) => self.lib.layout = LAYOUTS[k.min(2)],
            Some(Some(SetHit::Opt(1, k))) => self.lib.across = k.min(4) as u8 + 1,
            Some(_) => return,
        }
        self.lib.scroll_px = 0;
        self.save_layouts();
    }

    /// Every view's layout, in `View::ALL` order.
    fn save_layouts(&mut self) {
        let at = View::ALL
            .iter()
            .position(|v| *v == self.lib.view)
            .unwrap_or(0);
        self.lists.views[at] = self.lib;
        let words: Vec<String> = self.lists.views.iter().map(|s| s.layout_word()).collect();
        let save = settings::set("v5_layout", &words.join(","));
        self.cmds.extend(save.map(Cmd::Save));
    }

    /// Put the saved layouts on each view (and the one showing): `v5_layout`, else v0.4's
    /// `lib_views` (same view order).
    pub(super) fn load_layouts(&mut self) {
        let Some(words) = settings::get("v5_layout").or_else(|| settings::get("lib_views")) else {
            return;
        };
        for (st, w) in self.lists.views.iter_mut().zip(words.split(',')) {
            st.set_layout_word(w);
        }
        let at = View::ALL
            .iter()
            .position(|v| *v == self.lib.view)
            .unwrap_or(0);
        (self.lib.layout, self.lib.across) =
            (self.lists.views[at].layout, self.lists.views[at].across);
    }
}
