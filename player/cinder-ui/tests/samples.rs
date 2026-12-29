//! Covers handed to the sample songs (the themes site): one value for the process, so a process of
//! their own.
use cinder_ui::art::Image;
use cinder_ui::look::DataLook;
use cinder_ui::preview::{self, Shot};
use cinder_ui::samples;
use cinder_ui::text::FontSet;

fn plain(side: usize, rgb: [u8; 3]) -> Image {
    Image {
        w: side,
        h: side,
        rgb: rgb.repeat(side * side),
    }
}

#[test]
fn the_sample_songs_wear_the_covers_they_are_given() {
    let f = FontSet::load();
    let look = DataLook::parse("t", "format = 2\nname = T\nshape.cover = circle\n").unwrap();
    let tokens = cinder_ui::theme::CINDER;
    let draw = |screen, sample| {
        let shot = Shot {
            screen,
            huge: false,
            crop: false,
            night: false,
            sample,
        };
        preview::draw(&f, &look, &tokens, shot).buf
    };
    let mid = |b: &[u32]| b[200 * 480 + 240];
    let before = [draw(0, 0), draw(1, 0), draw(0, 3)];

    // A cover that is no square is left out.
    let mut odd = plain(32, [9, 9, 9]);
    odd.h = 16;
    samples::set(vec![odd, plain(480, [200, 0, 0]), plain(100, [0, 0, 200])]);
    assert_eq!(mid(&draw(0, 0)), 0xc8_0000);
    // The next one, though the look and the song's name are the same (nothing is held by name).
    samples::play(1);
    assert_eq!(mid(&draw(0, 0)), 0x00_00c8);
    samples::play(2);
    assert_eq!(mid(&draw(0, 0)), 0xc8_0000, "round and round");
    assert_ne!(draw(1, 0), before[1], "the list's covers too");
    assert_eq!(draw(0, 3), before[2], "a song without a cover has none");

    samples::set(vec![]);
    assert_eq!([draw(0, 0), draw(1, 0), draw(0, 3)], before);
}
