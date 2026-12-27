//! The test themes of a scene (`cinder-ui/tests/scene-theme.py`), loaded from their folders by the
//! player's PNG reader and drawn. `SCENE_OUT=<folder>` also writes what they look like.

use cinder_ui::canvas::{H, W};
use cinder_ui::look::{self, DataLook};
use cinder_ui::preview::{self, Shot};
use cinder_ui::scene::{Control, Live};
use cinder_ui::text::FontSet;
use std::path::Path;

fn theme(id: &str) -> DataLook {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui/tests"));
    let palettes = cinder_ui::palette::builtins();
    let decode = cinder_core::png_rgba::decode_png_rgba;
    let (ok, bad) = look::read_folder(root, &palettes, decode);
    let found = ok.into_iter().find(|d| d.id == id);
    found.unwrap_or_else(|| panic!("{id}: {bad:?}"))
}

#[test]
fn the_test_themes_load_and_draw_every_way() {
    let f = FontSet::load();
    let out = std::env::var("SCENE_OUT").ok();
    let tokens = cinder_ui::theme::CINDER;
    let (up, side) = (theme("scene-theme"), theme("scene-turned"));
    assert!(up.warnings.is_empty(), "{:?}", up.warnings);
    let shot = Shot {
        screen: 0,
        huge: false,
        crop: false,
        night: false,
        sample: 0,
    };
    let draw = |name: &str, d: &DataLook, shot: Shot, live: Live| {
        let c = preview::draw_live(&f, d, &tokens, shot, live);
        if let Some(dir) = &out {
            let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
            let mut e = png::Encoder::new(file, W as u32, H as u32);
            e.set_color(png::ColorType::Rgb);
            let rgb: Vec<u8> = (c.buf.iter())
                .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
                .collect();
            e.write_header().unwrap().write_image_data(&rgb).unwrap();
        }
        c.buf
    };
    let live = preview::live;
    let big = draw("big", &up, shot, live());
    let huge = draw("huge", &up, Shot { huge: true, ..shot }, live());
    let night = draw(
        "night",
        &up,
        Shot {
            night: true,
            ..shot
        },
        live(),
    );
    let pressed = draw(
        "pressed",
        &up,
        shot,
        Live {
            press: Some(Control::Button(1)),
            time_left: true,
            sleep_on: true,
            ..live()
        },
    );
    let later = draw(
        "later",
        &up,
        shot,
        Live {
            clock_ms: 700,
            ..live()
        },
    );
    let turned = draw("turned", &side, shot, live());
    draw("turned-huge", &side, Shot { huge: true, ..shot }, live());
    for (name, other) in [
        ("huge", &huge),
        ("night", &night),
        ("pressed", &pressed),
        ("later", &later),
        ("turned", &turned),
    ] {
        assert!(*other != big, "{name} looks as Big does");
    }
    // The same moment twice is the same picture: nothing moves by anything but the clock.
    assert_eq!(draw("big", &up, shot, live()), big);
}
