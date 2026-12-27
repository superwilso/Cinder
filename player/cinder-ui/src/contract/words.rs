//! What a theme's own words (`decor`) cannot show, found with the fonts and the sample song: the
//! theme loads all the same. Apart from [`super::report`], which the player runs with no fonts.

use super::Report;
use crate::look::DataLook;
use crate::np5;
use crate::text::FontSet;

/// Adds what is found in `d`'s own words to its warnings and marks.
pub fn add(d: &mut DataLook, f: &FontSet) {
    let place = np5::Place {
        n: 3,
        count: 12,
        next: "Box of Stones",
        year: 1977,
        track: 3,
        khz: 192,
        kbps: 9216,
    };
    let v = np5::values(&np5::sample(), place);
    let mut out = Report::default();
    crate::look::with_active(d, || {
        let np = (["big", "crop", "huge"].iter().zip(&d.sizes.decor)).map(|x| (x, "", true));
        let lock = (["big", "huge"].iter().zip(&d.sizes.lock_decor)).map(|x| (x, "lock.", false));
        for ((size, own), screen, slides) in np.chain(lock) {
            for (slot, why) in own.odd(f, &v, slides) {
                out.warn(&format!("layout.{size}.{screen}{slot}"), slot, size, why);
            }
        }
    });
    d.warnings.extend(out.warnings());
    d.marks.extend(out.marks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_will_not_show_whole_are_warned_about() {
        let _turn = crate::look::tests::TURN
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _size = crate::text::scale_guard(); // widths: another test's 140 % must not leak in
        let f = FontSet::load();
        let said = |line: &str| {
            let mut d = DataLook::parse("p", &format!("format = 2\n{line}\n")).unwrap();
            add(&mut d, &f);
            let of = |m: &crate::contract::Mark| m.key.starts_with(line.split(' ').next().unwrap());
            (d.marks.iter().filter(|m| of(m)))
                .map(|m| m.text.clone())
                .collect::<Vec<_>>()
        };
        let lock = |w: &str| said(&format!("layout.big.lock.text.1 = 24,300 w200 size 28 {w}"));
        assert_eq!(lock("\"{title}\""), Vec::<String>::new());
        assert!(lock("\"Mine, on {date}\"")[0].contains("wider than its box"));
        assert!(lock("\"Hi 🔥\"")[0].contains("🔥"));
        assert!(lock("\"{tilte}\"")[0].contains("{tilte}"));
        assert!(lock("cells \"DEPARTURES AT TEN\"")[0].contains("first 9"));
        // On Now Playing long words slide, so they are whole in the end.
        let np = said("layout.huge.text.2 = 24,400 w120 size 28 \"Track {n} of {count}, {album}\"");
        assert_eq!(np, Vec::<String>::new());
    }
}
