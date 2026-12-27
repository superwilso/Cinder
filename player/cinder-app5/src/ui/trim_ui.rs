//! The screen has gone dark: what was only kept to draw the next frame sooner is let go. The rows and
//! the grid make theirs again when they are next on screen.

use super::*;

impl Ui {
    pub(crate) fn trim(&mut self) {
        cinder_ui::art::forget();
        if self.screen == Screen::Library || self.snap.grid.is_empty() {
            return;
        }
        // The backend's copy, and the one the last frame was drawn from.
        self.cmds
            .push(Cmd::GridWant(Vec::new(), self.snap.grid_edge));
        Arc::make_mut(&mut self.snap).grid = Default::default();
    }
}

/// The shell calls this two seconds after the screen went off, on the thread that draws.
#[no_mangle]
pub extern "C" fn cinder_trim() {
    crate::with_ui(|u| {
        u.trim();
        0
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{draw, test_ui};

    #[test]
    fn a_dark_screen_lets_the_grid_go_unless_waking_shows_it() {
        let (mut u, s) = (test_ui(), Snapshot::default());
        let img = cinder_ui::art::gradient_image(&u.theme, 142, 142, "x", 1.0);
        let s = Snapshot {
            grid: Arc::new([(1, Arc::new(img))].into_iter().collect()),
            grid_edge: 142,
            ..s
        };
        draw(&mut u, &Arc::new(s.clone()));
        u.go(Screen::Library);
        u.cmds.clear();
        u.trim();
        assert!(u.cmds.is_empty() && u.snap.grid.len() == 1);
        u.go(Screen::NowPlaying);
        u.trim();
        assert!(matches!(&u.cmds[..], [Cmd::GridWant(a, 142)] if a.is_empty()));
        assert!(u.snap.grid.is_empty());
    }
}
