//! The themes bundle: ordinary theme folders (`themes-bundle/`) in one zip, which
//! `tools/bundle_themes.py` packs. The file is a part (`parts.rs`, the installer's "Themes bundle");
//! without it none of them is listed. The zip is read, used and let go: at the start for each
//! `theme.conf`, then for the pictures of the theme in use.

use super::files::{self, Decode};
use super::import::zip_members;
use super::{load_folder, DataLook, FILE_NAME};
use crate::palette::Palette;
use crate::parts::Part;
use std::collections::BTreeMap;

static ZIP: Part = Part::new("themes.zip", include_bytes!("../../assets/themes.zip"));

/// The bundle's themes by id, without their pictures. A test holds every one of them to what a
/// theme folder on the drive is held to, so nothing is checked here.
pub fn themes() -> Vec<DataLook> {
    let Some(zip) = ZIP.once() else {
        return Vec::new();
    };
    let confs = zip_members(&zip, |n| {
        let (id, file) = n.split_once('/')?;
        (file == FILE_NAME).then(|| id.to_string())
    });
    let text = |b: Vec<u8>| String::from_utf8(b).map_err(|e| e.to_string());
    load_folder(confs.into_iter().map(|(id, b)| (id, text(b))).collect()).0
}

/// The bundle's theme `id` alone, without its pictures.
pub fn theme(id: &str) -> Option<DataLook> {
    load_folder(vec![(id.to_string(), Ok(conf(id)?))]).0.pop()
}

/// Theme `id`'s `theme.conf`, for a variation that starts from it.
pub(super) fn conf(id: &str) -> Option<String> {
    let zip = ZIP.once()?;
    let name = format!("{id}/{FILE_NAME}");
    let found = zip_members(&zip, |n| (n == name).then(String::new));
    String::from_utf8(found.into_iter().next()?.1).ok()
}

/// Theme `id`'s files, by name: its own, over its base's when it is a variation that takes them.
pub fn files_of(id: &str) -> BTreeMap<String, Vec<u8>> {
    let zip = ZIP.once().unwrap_or_default();
    let of = |id: &str| -> BTreeMap<String, Vec<u8>> {
        let mine = |n: &str| Some(n.strip_prefix(id)?.strip_prefix('/')?.to_string());
        zip_members(&zip, mine).into_iter().collect()
    };
    let own = of(id);
    let conf = own.get(FILE_NAME).and_then(|c| std::str::from_utf8(c).ok());
    let base = conf.and_then(|c| {
        (super::vary::value(c, "variation.whole") != Some("yes"))
            .then(|| super::vary::value(c, "variation.of"))?
    });
    let mut all = base.map(of).unwrap_or_default();
    all.extend(own);
    all
}

/// Give `d` the pictures and font it names, out of `held` ([`files_of`]). The problems, if any.
pub fn attach(
    d: &mut DataLook,
    held: &BTreeMap<String, Vec<u8>>,
    decode: Decode,
    palettes: &[Palette],
) -> Vec<String> {
    let (mut errs, missing) = files::attach_held(d, held, decode);
    errs.extend(missing.iter().map(|n| format!("{n} is not there")));
    errs.extend(files::settle(d, palettes));
    errs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_folder_of_the_bundle_is_in_the_zip_and_reads_as_a_theme() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/themes-bundle");
        let mut want: Vec<String> = (std::fs::read_dir(dir).unwrap())
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        want.sort();
        let got: Vec<String> = themes().into_iter().map(|t| t.id).collect();
        assert_eq!(got, want);
        for id in &want {
            for f in std::fs::read_dir(format!("{dir}/{id}")).unwrap() {
                let f = f.unwrap();
                let name = f.file_name().into_string().unwrap();
                let held = files_of(id);
                assert_eq!(
                    held.get(&name),
                    std::fs::read(f.path()).ok().as_ref(),
                    "{id}/{name}"
                );
            }
        }
        assert!(files_of("winamp").is_empty(), "a whole name, not its start");
        // A variation draws its base's pictures; a whole one only its own.
        let base = files_of("winamp-ember");
        assert_eq!(files_of("winamp-ember-big")["main.png"], base["main.png"]);
        assert!(!files_of("cassette-clear").contains_key("deck.png"));
    }

    /// A page's ground may end in a second colour (`bg.to`), on every page: Two-Tone's navy half
    /// took the names of a list's lower songs with it.
    #[test]
    fn letters_are_read_on_both_ends_of_a_page() {
        use embedded_graphics::pixelcolor::{raw::RawU24, Rgb888};
        let rgb = |c: u32| Rgb888::from(RawU24::new(c));
        let pal = crate::palette::builtins();
        for t in themes() {
            let own = t.own_tokens(&pal).0;
            for (to, (on, when)) in t.bg_to.iter().zip([(own.day, "day"), (own.night, "night")]) {
                let Some(to) = *to else { continue };
                let got = crate::palette::contrast(rgb(on.ink), rgb(to));
                assert!(got >= 4.5, "{}: {got:.1} to 1 at the foot by {when}", t.id);
            }
        }
    }
}
