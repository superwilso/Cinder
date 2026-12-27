//! A theme's back arrow (`layout.<size>.back`).

use super::*;
use crate::contract;
use crate::sizes::Sizes;

const V: Shown = Shown {
    size: Size::Big,
    crop: false,
    small: false,
    ends: false,
};

fn themed(lines: &[(&str, &str)]) -> Sizes {
    let mut s = Sizes::default();
    for (k, v) in lines {
        assert_eq!(s.set_layout(k, v), Ok(true), "{k} = {v}");
    }
    s
}

fn lay(s: &Sizes, v: Shown) -> Layout {
    let i = col(v);
    layout_of(&s.now_playing[i], &s.np_slots[i], v, true, 4)
}

fn target(s: &Sizes, v: Shown) -> Option<(i32, i32, i32, i32)> {
    lay(s, v).at(Hit::Back).map(|t| t.bounds())
}

fn draw(s: &Sizes) -> Vec<u32> {
    let _scale = crate::text::scale_guard();
    let f = crate::text::FontSet::load();
    let mut c = crate::canvas::Canvas::new();
    let geo = (&s.now_playing[0], &s.np_slots[0]);
    let t = Theme::day();
    render_of(&mut c, &t, &f, &sample(), V, &Tool::DEFAULT, geo);
    c.buf
}

#[test]
fn it_is_drawn_in_its_chip_and_changes_nothing_else() {
    let plain = draw(&Sizes::default());
    let with = draw(&themed(&[("big.back", "100,300")]));
    let w = crate::canvas::W;
    let changed: Vec<(usize, usize)> = (0..plain.len())
        .filter(|&i| plain[i] != with[i])
        .map(|i| (i % w, i / w))
        .collect();
    assert!(!changed.is_empty(), "nothing drawn");
    for (x, y) in changed {
        assert!(
            (100..164).contains(&x) && (300..356).contains(&y),
            "{x},{y}"
        );
    }
}

#[test]
fn it_is_where_the_theme_puts_it_and_nowhere_unless_asked() {
    assert_eq!(target(&Sizes::default(), V), None);
    let s = themed(&[("big.back", "100,300")]);
    assert_eq!(target(&s, V), Some((100, 300, 64, 56)));
    assert_eq!(lay(&s, V).hit(130, 320), Some(Hit::Back), "over the cover");
    // The other sizes have their own lines.
    let huge = Shown {
        size: Size::Huge,
        ..V
    };
    assert_eq!(target(&s, huge), None);
    // Cinder places Night's small cover and what is by it: no arrow there.
    assert_eq!(target(&s, Shown { small: true, ..V }), None);
}

/// Within 24 px of a side or the foot the target runs to the glass; never up into the status bar.
#[test]
fn a_near_edge_is_part_of_the_target() {
    for (line, want) in [
        ("24,48", (0, 48, 88, 56)),
        ("25,48", (25, 48, 64, 56)),
        ("392,48", (392, 48, 88, 56)),
        ("391,48", (391, 48, 64, 56)),
        ("100,720", (100, 720, 64, 80)),
        ("100,36", (100, 36, 64, 56)),
    ] {
        let s = themed(&[("big.back", line)]);
        assert_eq!(target(&s, V), Some(want), "{line}");
    }
}

/// It lies over whatever it is put on, the title's band included.
#[test]
fn it_wins_over_what_is_under_it() {
    let s = themed(&[("big.back", "24,516")]);
    assert_eq!(lay(&s, V).hit(40, 530), Some(Hit::Back));
    assert_eq!(lay(&Sizes::default(), V).hit(40, 530), Some(Hit::Info));
}

#[test]
fn the_line_round_trips_and_a_bad_one_is_refused() {
    let s = themed(&[("big.back", "16,48")]);
    let part = |s: &Sizes| {
        let all = s.parts(false, false);
        let back = all.into_iter().find(|p| p.1.slot == "back").unwrap();
        (back.0, back.1.rect, back.1.value)
    };
    let (key, rect, value) = part(&s);
    assert_eq!(
        (key.as_str(), rect, value.as_str()),
        ("layout.big.back", (16, 48, 64, 56), "16,48")
    );
    assert_eq!(part(&themed(&[("big.back", &value)])).1, rect);
    for none in [
        Sizes::default(),
        themed(&[("big.back", "16,48"), ("big.back", "none")]),
    ] {
        let (_, rect, value) = part(&none);
        assert_eq!((rect, value.as_str()), ((0, 0, 0, 0), "none"));
        assert_eq!(target(&none, V), None);
    }
    for bad in ["", "16", "16,48 big", "a,b", "-1,48", "481,48", "16,801"] {
        let mut s = Sizes::default();
        assert!(s.set_layout("big.back", bad).is_err(), "{bad:?}");
        assert_eq!(s, Sizes::default(), "{bad:?} set something");
    }
}

#[test]
fn the_contract_holds_it_to_the_panel_and_says_what_it_covers() {
    let told = |lines: &[(&str, &str)]| {
        let r = contract::report(&themed(lines));
        (r.problems().join("\n"), r.warnings().join("\n"))
    };
    // Clear of everything: not a word, though it lies on the cover.
    let ok = told(&[
        ("big.page", "cover 480 @ 0,36 lyrics none"),
        ("big.back", "16,48"),
    ]);
    assert_eq!(ok, (String::new(), String::new()));
    let (no, _) = told(&[("big.back", "440,48")]);
    assert!(
        no.contains("`layout.big.back`: 64 × 56 at 440,48 runs off"),
        "{no}"
    );
    let (_, warned) = told(&[
        ("big.page", "cover 480 @ 0,36 lyrics none"),
        ("big.back", "16,0"),
    ]);
    assert!(
        warned.contains("starts at 0, under the status bar"),
        "{warned}"
    );
    // Cover's corner: the lyrics chip is there too.
    let (_, warned) = told(&[("big.back", "16,48")]);
    let both = "the tap areas of the back arrow and the lyrics button overlap: the back arrow wins";
    assert!(warned.contains(both), "{warned}");
    // It does not count as a way to Places or Settings.
    let (_, warned) = told(&[("big.toolbar", "none"), ("big.back", "16,400")]);
    assert!(
        warned.contains("nothing on Now Playing leads to Places"),
        "{warned}"
    );
}
