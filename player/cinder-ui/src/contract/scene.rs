//! The contract for a theme's own pictures and controls (`crate::scene`). Where they may lie is the
//! parser's: off the page is already refused there.

use super::{Report, TARGET};
use crate::scene::{Do, Scene, MOST_PIXELS, MOVING};
use crate::sizes::Sizes;

pub(super) fn check(s: &Sizes, r: &mut Report) {
    for (scene, size) in s.scene.iter().zip(["big", "crop", "huge"]) {
        let n = scene.moving();
        if n > MOVING {
            let why = format!("{n} pictures move, at most {MOVING}");
            r.refuse(&format!("layout.{size}.pic"), "pic", size, why);
        }
        let px = scene.pixels();
        if px > MOST_PIXELS {
            let why = format!(
                "the pictures and buttons hold {} million pixels, at most {}: use smaller boxes, fewer \
                 frames or fewer levels",
                px >> 20,
                MOST_PIXELS >> 20
            );
            r.refuse(&format!("layout.{size}.pic"), "pic", size, why);
        }
        buttons(scene, size, r);
    }
}

/// Buttons too small to hit, and buttons over each other.
fn buttons(scene: &Scene, size: &str, r: &mut Report) {
    let all = (crate::scene::BUTTON_SLOTS.iter().zip(&scene.buttons))
        .filter_map(|(slot, b)| Some((*slot, b.as_ref()?.rect)));
    let mut seen: Vec<(&str, crate::slots::Rect)> = Vec::new();
    let mut small: Vec<&'static str> = Vec::new();
    for (slot, (x, y, w, h)) in all {
        let key = format!("layout.{size}.{slot}");
        if w < TARGET || h < TARGET {
            small.push(slot);
        }
        for &(other, (ox, oy, ow, oh)) in &seen {
            if x < ox + ow && ox < x + w && y < oy + oh && oy < y + h {
                let why = format!("`{other}` and `{slot}` overlap: `{slot}` takes the tap");
                r.warn(&key, slot, size, why);
            }
        }
        seen.push((slot, (x, y, w, h)));
    }
    // One line for them all: a Winamp arrangement has sixteen.
    if let Some(first) = small.first() {
        let why = format!(
            "hard to tap, under {TARGET} px one way or both: `{}`",
            small.join("`, `")
        );
        r.warn(&format!("layout.{size}.{first}"), first, size, why);
    }
}

/// Whether the theme's own buttons do what deleting Cinder's `slot` took away.
pub(super) fn replaces(scene: &Scene, slot: &str) -> bool {
    let any = |acts: &[Do]| acts.iter().any(|&a| scene.does(a));
    let play = any(&[Do::PlayPause, Do::Play]);
    let (prev, next) = (scene.does(Do::Prev), scene.does(Do::Next));
    match slot {
        "transport" => play && prev && next,
        "transport.play" => play,
        "transport.prev" => prev,
        "transport.next" => next,
        "transport.shuffle" => scene.does(Do::Shuffle),
        "transport.repeat" => scene.does(Do::Repeat),
        "like" => scene.does(Do::Like),
        "title" => scene.does(Do::Info) || scene.letters.iter().any(Option::is_some),
        "times" => scene.letters.iter().any(Option::is_some),
        _ => false,
    }
}
