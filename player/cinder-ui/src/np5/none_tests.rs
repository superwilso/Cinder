//! Deleting parts (`none`), and where a tap goes when targets lie over one another.

use super::*;
use crate::canvas::Canvas;
use crate::sizes::Sizes;
use crate::text::FontSet;

const BIG_V: Shown = Shown {
    size: Size::Big,
    crop: false,
    small: false,
    ends: false,
};

fn sizes(lines: &[(&str, &str)]) -> Sizes {
    let mut s = Sizes::default();
    for (k, v) in lines {
        assert_eq!(s.set_layout(&format!("big.{k}"), v), Ok(true), "{k} = {v}");
    }
    s
}

fn lay(s: &Sizes) -> Layout {
    layout_of(&s.now_playing[0], &s.np_slots[0], BIG_V, true, 4)
}

fn draw(s: &Sizes) -> Vec<u32> {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let mut c = Canvas::new();
    let np = NowPlaying {
        lyrics: true,
        ..sample()
    };
    let (g, sl) = (&s.now_playing[0], &s.np_slots[0]);
    render_of(
        &mut c,
        &Theme::day(),
        &f,
        &np,
        BIG_V,
        &Tool::DEFAULT,
        (g, sl),
    );
    c.buf
}

const BUTTONS: [(&str, Hit); 5] = [
    ("prev", Hit::Prev),
    ("play", Hit::PlayPause),
    ("next", Hit::Next),
    ("shuffle", Hit::Shuffle),
    ("repeat", Hit::Repeat),
];

#[test]
fn every_slot_parts_lists_takes_none_and_is_listed_back() {
    let all = Sizes::default().parts(false, false);
    let slots: Vec<&str> = all.iter().map(|p| p.1.slot).collect();
    for want in [
        "page",
        "title",
        "like",
        "back",
        "rail",
        "times",
        "transport",
        "toolbar",
        "codec",
        "clock",
        "veil",
        "elapsed",
        "facts",
    ] {
        assert!(slots.contains(&want), "{want} in {slots:?}");
    }
    for slot in slots
        .iter()
        .copied()
        .chain([
            "extras",
            "transport.prev",
            "transport.play",
            "transport.next",
        ])
        .chain(["transport.shuffle", "transport.repeat"])
    {
        let s = sizes(&[(slot, "none")]);
        let p = s.parts(false, false);
        let one = p
            .iter()
            .find(|p| p.1.slot == slot)
            .unwrap_or_else(|| panic!("{slot} listed"));
        assert_eq!(
            (one.1.value.as_str(), one.1.rect),
            ("none", (0, 0, 0, 0)),
            "{slot}"
        );
        assert_eq!(one.0, format!("layout.big.{slot}"));
    }
    // A button is not a part to give a place: only `none`.
    let e = Sizes::default()
        .set_layout("big.transport.play", "640")
        .unwrap_err();
    assert!(e.contains("none"), "{e}");
}

/// A deleted part has no picture: the screen differs from the full one and, for the controls,
/// has no target either.
#[test]
fn a_deleted_part_has_no_picture_and_no_target() {
    let full = draw(&Sizes::default());
    let hits = |s: &Sizes| lay(s).regions().iter().map(|r| r.1).collect::<Vec<_>>();
    let base = hits(&Sizes::default());
    let gone = |slot: &str| sizes(&[(slot, "none")]);
    for (slot, hit) in BUTTONS {
        let s = gone(&format!("transport.{slot}"));
        assert_ne!(draw(&s), full, "{slot} is still drawn");
        assert!(
            base.contains(&hit) && !hits(&s).contains(&hit),
            "{slot} still takes taps"
        );
        // Its neighbours stay.
        assert_eq!(hits(&s).len(), base.len() - 1, "{slot}");
    }
    let s = gone("transport");
    assert_ne!(draw(&s), full);
    for (_, hit) in BUTTONS {
        assert!(!hits(&s).contains(&hit), "{hit:?} after transport none");
    }
    let s = gone("like");
    assert_ne!(draw(&s), full);
    assert!(!hits(&s).contains(&Hit::Like));
    let s = gone("toolbar");
    assert_ne!(draw(&s), full);
    assert!((0..4).all(|i| !hits(&s).contains(&Hit::Toolbar(i))));
    let s = gone("title");
    assert_ne!(draw(&s), full);
    assert!(!hits(&s).contains(&Hit::Info));
    let s = gone("page");
    assert_ne!(draw(&s), full);
    assert!(!hits(&s).contains(&Hit::Lyrics));
    let s = gone("rail");
    assert_ne!(draw(&s), full);
    let mid = (s.now_playing[0].rail_top + s.now_playing[0].rail_bot) / 2;
    assert!(lay(&Sizes::default()).grabs(240, mid) && !lay(&s).grabs(240, mid));
    assert_ne!(draw(&gone("times")), full);
    let s = gone("extras");
    assert_ne!(draw(&s), full);
    for hit in [Hit::Like, Hit::Shuffle, Hit::Repeat] {
        assert!(!hits(&s).contains(&hit), "{hit:?} after extras none");
    }
    assert!(hits(&s).contains(&Hit::PlayPause));
    // The parts only a theme places: drawn when set, back to nothing at none.
    for (slot, line) in [
        ("back", "16,48"),
        ("codec", "24,468"),
        ("clock", "0,52 480x250"),
        ("veil", "0,424 480x116"),
        ("elapsed", "18,240 456x122"),
        ("facts", "212,56 244x176"),
    ] {
        assert_ne!(draw(&sizes(&[(slot, line)])), full, "{slot} draws");
        let s = sizes(&[(slot, "none")]);
        assert_eq!(draw(&s), full, "{slot} none draws nothing");
    }
}

/// Every control gone, then one alone: no divide by zero, nothing drawn off, the one in the middle.
#[test]
fn the_transport_survives_losing_controls() {
    let none = sizes(&BUTTONS.map(|(b, _)| {
        (
            Box::leak(format!("transport.{b}").into_boxed_str()) as &str,
            "none",
        )
    }));
    draw(&none);
    assert_eq!(
        none.parts(false, false)
            .iter()
            .find(|p| p.1.slot == "transport")
            .unwrap()
            .1
            .value,
        "none"
    );
    let one = sizes(&[
        ("transport.prev", "none"),
        ("transport.next", "none"),
        ("transport.shuffle", "none"),
        ("transport.repeat", "none"),
    ]);
    draw(&one);
    let ty = one.now_playing[0].row_top + one.now_playing[0].row_h / 2;
    assert_eq!(lay(&one).hit(240, ty), Some(Hit::PlayPause));
    // Pitch with one control, and with the extras gone.
    draw(&sizes(&[
        ("transport", "640 pitch 100"),
        ("transport.play", "none"),
    ]));
    draw(&sizes(&[
        ("extras", "none"),
        ("transport.prev", "none"),
        ("transport.next", "none"),
    ]));
}

/// Where targets overlap the part drawn last wins: the toolbar, the extras, the transport, the
/// seek bar, the heart, the title, the Lyrics chip, a facts block, in that order of priority,
/// which is `render`'s order read backwards.
#[test]
fn where_targets_overlap_the_part_drawn_last_takes_the_tap() {
    // The heart over Play: the transport is drawn after the heart.
    let s = sizes(&[("like", "230,640")]);
    assert_eq!(lay(&s).hit(240, 660), Some(Hit::PlayPause));
    assert_eq!(
        lay(&s).hit(300, 660),
        Some(Hit::Next),
        "and the heart is not there"
    );
    // The title block over the toolbar: the toolbar is drawn last.
    let s = sizes(&[("title", "24,720 w432")]);
    assert_eq!(lay(&s).hit(60, 740), Some(Hit::Toolbar(0)));
    assert_eq!(
        lay(&s).hit(60, 722),
        Some(Hit::Shuffle),
        "the transport is over the title too"
    );
    // The title over the heart: the heart is drawn after the title.
    let s = sizes(&[("title", "24,516 w432"), ("like", "400,516")]);
    assert_eq!(lay(&s).hit(430, 540), Some(Hit::Like));
    assert_eq!(lay(&s).hit(100, 540), Some(Hit::Info));
    // The seek bar under the transport: a finger on Play is Play's, beside it the bar's.
    let s = sizes(&[("rail", "24,640 w432")]);
    assert!(!lay(&s).grabs(240, 640));
    let s = sizes(&[("rail", "24,500 w432")]);
    assert!(lay(&s).grabs(240, 500));
    // The Lyrics chip is drawn over a facts block, and the title over the chip.
    let s = sizes(&[("facts", "24,40 200x120")]);
    assert_eq!(lay(&s).hit(60, 70), Some(Hit::Lyrics));
    assert_eq!(lay(&s).hit(150, 130), Some(Hit::Info));
    let s = sizes(&[("title", "24,40 w300")]);
    assert_eq!(
        lay(&s).hit(60, 70),
        Some(Hit::Info),
        "the title is drawn over the chip"
    );
}

/// A deleted part takes its place in the parts list back when it is given a line again.
#[test]
fn a_deleted_part_comes_back_with_a_line() {
    let mut s = sizes(&[("title", "none")]);
    assert_eq!(s.set_layout("big.title", "24,494 w368"), Ok(true));
    assert_eq!(
        s.parts(false, false),
        sizes(&[("title", "24,494 w368")]).parts(false, false)
    );
}
