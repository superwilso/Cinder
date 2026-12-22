//! Colours ▸ Accent: the six dots, the listener's own colour, and a palette that brings its own.

use super::tests::{draw, test_ui};
use super::*;
use crate::prefs::Group;
use crate::settings;
use cinder_ui::accent5;
use cinder_ui::set5::SetHit;
use cinder_ui::theme::{Accent, CINDER};
use cinder_ui::theme5::{self, TrialHit};

fn tap(u: &mut Ui, s: &Arc<Snapshot>, g: Group, want: SetHit) {
    let at = (44..720)
        .step_by(4)
        .flat_map(|y| (4..480).step_by(4).map(move |x| (x, y)))
        .find(|&(x, y)| u.set_hit(g, x, y) == Some(want));
    let (x, y) = at.unwrap_or_else(|| panic!("{want:?} is nowhere"));
    u.tap(x, y);
    draw(u, s);
}

fn bar(u: &mut Ui, s: &Arc<Snapshot>, want: TrialHit) {
    let y = theme5::trial_top(u.size) + 40;
    let hit = |x: &i32| theme5::trial_hit(&u.fonts, u.size, *x, y) == Some(want);
    let x = (0..480).find(hit).unwrap();
    u.tap(x, y);
    draw(u, s);
}

#[test]
fn any_colour_is_an_accent_and_goes_back() {
    let _turn = settings::fresh();
    let s = Arc::new(Snapshot::default());
    let mut u = test_ui();
    u.prefs_rev = Some(0);
    draw(&mut u, &s);
    let amber = u.theme.acc;
    u.go(Screen::Settings(Group::Colours));
    draw(&mut u, &s);
    // The last dot opens the page, and changes nothing by itself.
    tap(&mut u, &s, Group::Colours, SetHit::Opt(1, Accent::COUNT));
    assert_eq!(u.screen, Screen::Settings(Group::Accent));
    assert_eq!(u.theme.acc, amber);
    let grid = accent5::grid(&CINDER);
    let acc = |k: usize| cinder_ui::theme::rgb(grid[k]);
    // Two colours tried: Go back returns to what was there before the first.
    for k in [21, 30] {
        tap(&mut u, &s, Group::Accent, SetHit::Opt(0, k));
        assert_eq!(u.theme.acc, acc(k), "worn at once");
    }
    bar(&mut u, &s, TrialHit::Back);
    assert_eq!(
        (u.theme.acc, &u.screen),
        (amber, &Screen::Settings(Group::Accent))
    );
    // Keep goes back to Colours, with the last dot on.
    tap(&mut u, &s, Group::Accent, SetHit::Opt(0, 30));
    bar(&mut u, &s, TrialHit::Keep);
    assert_eq!(
        (u.theme.acc, &u.screen),
        (acc(30), &Screen::Settings(Group::Colours))
    );
    // Under the bar the page answers as ever: its return bar, once the bar is gone.
    assert!(!u.accent_trial());
    // A palette with its own keeps it, until told otherwise; then the colour is made to read there.
    drop(settings::set("v5_colours", "paper"));
    draw(&mut u, &s);
    let paper = s.looks.palette("paper").unwrap().tokens;
    let own = paper.theme(false, Accent::Amber).acc;
    assert_eq!(u.theme.acc, own);
    tap(&mut u, &s, Group::Colours, SetHit::Opt(1, 1));
    let worn = accent5::wear(&paper, grid[30]).theme(false, Accent::Amber);
    assert_eq!((u.theme.acc, u.theme.acc != own), (worn.acc, true));
    // One of the six dots takes over from the colour, here made to read as well.
    tap(
        &mut u,
        &s,
        Group::Colours,
        SetHit::Opt(2, Accent::Mint.index()),
    );
    assert_eq!(settings::get("v5_accent").as_deref(), Some(""));
    let mint = accent5::wear(&paper, Accent::Mint.tokens(false).acc);
    assert_eq!(u.theme.acc, mint.theme(false, Accent::Amber).acc);
}
