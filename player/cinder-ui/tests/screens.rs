//! Tests that draw whole screens. They change process-wide state (the active look, the bar flags),
//! so they live in their own process and take turns.

use cinder_ui::look::DataLook;
use cinder_ui::preview::{self, Shot, SCREENS};
use cinder_ui::text::FontSet;
use cinder_ui::{hostile, theme};

static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Cinder's own look and every shipped theme fit the hostile names.
#[test]
fn cinder_and_the_shipped_themes_fit_hostile_names() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
    let mut bad = hostile::check(Default::default());
    for e in std::fs::read_dir(root).unwrap().flatten() {
        let id = e.file_name().into_string().unwrap();
        let body = std::fs::read_to_string(e.path().join(cinder_ui::look::FILE_NAME)).unwrap();
        let d = DataLook::parse(&id, &body).unwrap();
        bad.extend(hostile::check(d).into_iter().map(|b| format!("{id}: {b}")));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each theme face (v0.5 `type.font`) fits the hostile names at Big and Huge, in Cinder's own
/// look and in every shipped theme; a face that cannot is left out of `FontV`.
#[cfg(feature = "theme-fonts")]
#[test]
fn every_theme_font_fits_hostile_names() {
    use cinder_ui::look::FontV;
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/themes");
    let mut bad = Vec::new();
    for font in FontV::ALL
        .iter()
        .filter(|f| !matches!(f, FontV::Sans | FontV::Mono))
    {
        let mut looks = vec![("cinder".to_string(), DataLook::default())];
        for e in std::fs::read_dir(root).unwrap().flatten() {
            let id = e.file_name().into_string().unwrap();
            let body = std::fs::read_to_string(e.path().join(cinder_ui::look::FILE_NAME)).unwrap();
            looks.push((id.clone(), DataLook::parse(&id, &body).unwrap()));
        }
        for (id, mut d) in looks {
            d.font = *font;
            let tag = font.token();
            bad.extend(
                hostile::check(d)
                    .into_iter()
                    .map(|b| format!("{tag} {id}: {b}")),
            );
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Title and artist apart by the contract's reckoning (cap height above the line, a quarter
/// below), yet "Ǻ" over "gjpqy" touches: the measured check catches what the estimate misses.
#[test]
fn accents_on_descenders_are_caught() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let body = "name = Tight\nformat = 2\n\
                layout.big.lock.cover = none\n\
                layout.big.lock.title = 24,600 size 26\n\
                layout.big.lock.artist = 24,622 size 19\n";
    let d = DataLook::parse("tight", body).expect("the contract passes it");
    let bad = hostile::check(d);
    assert!(
        bad.iter()
            .any(|b| b.starts_with("Lock (big)") && b.contains("runs into")),
        "{bad:?}"
    );
}

/// Every screen draws, at both sizes and modes, and the samples differ.
#[test]
fn every_screen_draws_and_the_samples_differ() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let f = FontSet::load();
    let d = DataLook::default();
    let tokens = theme::CINDER;
    for (screen, (id, _)) in SCREENS.iter().enumerate() {
        let shot = |huge, night, sample| Shot {
            screen,
            huge,
            crop: false,
            night,
            sample,
        };
        let a = preview::draw(&f, &d, &tokens, shot(false, false, 0));
        assert_ne!(
            a.buf,
            preview::draw(&f, &d, &tokens, shot(true, false, 0)).buf
        );
        assert_ne!(
            a.buf,
            preview::draw(&f, &d, &tokens, shot(false, true, 0)).buf
        );
        let long = preview::draw(&f, &d, &tokens, shot(false, false, 1));
        if matches!(screen, 0 | 1 | 2 | 4) {
            assert_ne!(a.buf, long.buf, "{}", id);
        }
    }
}
