//! `--site THEMES PALETTES OUT [COVERS]`: what the themes website is built from (its contract is
//! `site/FORMAT.md` in the cinder-themes repo): every theme drawn on the six screens, every palette
//! on two, `site.json`, `keys.json` and `settings.json`. Cinder's own themes and palettes come first; the shared
//! ones are read as the player reads them and checked against the hostile names. COVERS is a folder of
//! square pictures for the sample songs, in name order; without it they have gradients.

use super::*;
use cinder_ui::json::json_str;
use cinder_ui::look::{self, DataLook};
use cinder_ui::palette::{self, Palette};
use cinder_ui::preview::{self, Shot, GALLERY, SCREENS};
use std::path::Path;

/// The version Cinder is at: the app's own Cargo.toml says it.
fn version() -> &'static str {
    let toml = include_str!("../../cinder-app5/Cargo.toml");
    let line = toml
        .lines()
        .find(|l| l.starts_with("version"))
        .unwrap_or("");
    line.split('"').nth(1).unwrap_or("")
}

struct Pal {
    p: Palette,
    builtin: bool,
    conf: String,
}

struct Theme {
    d: DataLook,
    builtin: bool,
    conf: String,
    files: Vec<String>,
}

fn strs(v: &[String]) -> String {
    let v: Vec<String> = v.iter().map(|s| json_str(s)).collect();
    format!("[{}]", v.join(","))
}

fn modes(tokens: &cinder_ui::theme::Tokens) -> String {
    let (d, n) = (
        preview::swatches(tokens, false),
        preview::swatches(tokens, true),
    );
    format!("\"day\":{},\"night\":{}", strs(&d), strs(&n))
}

fn light(tokens: &cinder_ui::theme::Tokens) -> bool {
    palette::luminance(preview::theme(tokens, false).bg) > 0.18
}

fn shot(f: &FontSet, d: &DataLook, tokens: &cinder_ui::theme::Tokens, s: Shot, path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).expect("create shots folder");
    write_png_best(&preview::gallery(f, d, tokens, s), &path.to_string_lossy());
}

#[test]
fn gallery_follows_the_theme_cover_while_the_editor_keeps_its_column() {
    let _turn = crate::tests::render_turn();
    let f = FontSet::load();
    let shot = Shot {
        screen: 0,
        huge: false,
        crop: false,
        night: false,
        sample: 0,
    };
    // A heart only in the cropped column, like Poster.
    let d = DataLook::parse("test", "format = 2\nname = Test\nnp.cover = crop\nlayout.big.like = none\nlayout.crop.like = 396,420\n").unwrap();
    let t = cinder_ui::theme::CINDER;
    let cropped = preview::gallery(&f, &d, &t, shot);
    let whole = preview::draw(&f, &d, &t, shot);
    assert_ne!(pixel_hash(&whole), pixel_hash(&cropped));
    let mut normal = d.clone();
    normal.np[0] = false;
    assert_eq!(
        pixel_hash(&whole),
        pixel_hash(&preview::gallery(&f, &normal, &t, shot))
    );
    assert_eq!(
        pixel_hash(&whole),
        pixel_hash(&preview::draw(&f, &normal, &t, shot))
    );
}

/// The pictures of `dir` in name order; one that cannot be read stops the build.
fn covers(dir: &Path) -> Result<Vec<cinder_ui::art::Image>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    files.retain(|p| p.extension().is_some_and(|x| x == "jpg" || x == "png"));
    files.sort();
    let read = |p: &std::path::PathBuf| {
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        cinder_core::art_load::decode(&bytes)
            .filter(|i| i.w == i.h)
            .ok_or_else(|| format!("{}: not a square picture", p.display()))
    };
    files.iter().map(read).collect()
}

/// Returns the exit code.
pub fn run(themes: &Path, palettes: &Path, out: &Path, sample_covers: Option<&Path>) -> i32 {
    match sample_covers.map_or(Ok(Vec::new()), covers) {
        Ok(all) => cinder_ui::samples::set(all),
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    }
    let mut refused: Vec<String> = Vec::new();
    // Palettes: Cinder's own, then the shared ones. A shared file with a built-in's id is shown as
    // the player ships it: the site shows what the player draws.
    let mut pals: Vec<Pal> = std::iter::once(("cinder", palette::CINDER_SOURCE))
        .chain(palette::SOURCES)
        .map(|(id, body)| Pal {
            p: if id == "cinder" {
                Palette::builtin()
            } else {
                Palette::parse(id, body).expect("a built-in palette loads")
            },
            builtin: true,
            conf: body.to_string(),
        })
        .collect();
    let files = palette::read_files(palettes);
    let (own, skipped) = palette::load_files(files.clone());
    for s in skipped {
        let (file, why) = s.split_once(": ").unwrap_or((&s, ""));
        refused.push(format!(
            "{}: {why}",
            palette::palette_stem(file).unwrap_or(file)
        ));
    }
    for p in own {
        let conf = files
            .iter()
            .find(|(n, _)| palette::palette_stem(n).is_some_and(|s| s.eq_ignore_ascii_case(&p.id)))
            .and_then(|(_, b)| b.clone().ok())
            .unwrap_or_default();
        if pals.iter().any(|b| b.p.id == p.id) {
            eprintln!(
                "note: palettes/{}.palette has a built-in's id; the site shows Cinder's own",
                p.id
            );
            continue;
        }
        pals.push(Pal {
            p,
            builtin: false,
            conf,
        });
    }
    let shipped = palette::builtins();
    let plain: Vec<Palette> = pals.iter().map(|p| p.p.clone()).collect();
    // Themes: Cinder's own, then the folder's by id.
    let mut all: Vec<Theme> = look::builtins()
        .into_iter()
        .map(|d| Theme {
            d,
            builtin: true,
            conf: String::new(),
            files: vec![look::FILE_NAME.into()],
        })
        .collect();
    for (t, (_, body)) in all.iter_mut().zip(look::BUILTIN) {
        t.conf = body.to_string();
    }
    let (ok, bad) = look::read_folder(themes, &plain, cinder_core::png_rgba::decode_png_rgba);
    for r in bad {
        refused.push(format!("{}: {}", r.id, r.problems.join("; ")));
    }
    let shared = ok;

    let f = FontSet::load();
    let shots = out.join("shots");
    let mut theme_json = Vec::new();
    let mut put = |t: &Theme| {
        // Each theme with the next cover, so the gallery is not one picture over and over.
        cinder_ui::samples::play(theme_json.len());
        // Cinder's own themes are drawn with the palettes that ship, whatever a shared file of the
        // same name says; the shared themes with the merged list.
        let tokens = t.d.own_tokens(if t.builtin { &shipped } else { &plain }).0;
        for (screen, (sid, _)) in SCREENS.iter().take(GALLERY).enumerate() {
            for (huge, size) in [(false, "big"), (true, "huge")] {
                for (night, mode) in [(false, "day"), (true, "night")] {
                    let s = Shot {
                        screen,
                        huge,
                        crop: false,
                        night,
                        sample: 0,
                    };
                    let path = shots.join(format!("themes/{}/{sid}-{size}-{mode}.png", t.d.id));
                    shot(&f, &t.d, &tokens, s, &path);
                }
            }
        }
        let opt = |o: &Option<String>| o.as_deref().map_or("null".to_string(), json_str);
        theme_json.push(format!(
            "{{\"id\":{},\"name\":{},\"author\":{},\"about\":{},\"version\":{},\"builtin\":{},\
             \"light\":{},\"huge\":{},\"palette\":{},\"of\":{},\"variation\":{},{},\"files\":{},\"warnings\":{},\"conf\":{}}}",
            json_str(&t.d.id),
            json_str(&t.d.name),
            opt(&t.d.author),
            opt(&t.d.about),
            opt(&t.d.version),
            t.builtin,
            light(&tokens),
            t.d.density == look::Density::Huge,
            opt(&t.d.palette),
            opt(&t.d.of),
            opt(&t.d.variation),
            modes(&tokens),
            strs(&t.files),
            strs(&t.d.warnings),
            json_str(&t.conf),
        ));
    };
    // Cinder's own first: the glyph cache fills in drawing order, so the editor's module, which
    // starts empty, draws these exactly as they are drawn here. The names check draws too, so it
    // waits.
    for t in &all {
        put(t);
    }
    for d in shared {
        let dir = themes.join(&d.id);
        let conf =
            look::read_small(&dir.join(look::FILE_NAME), look::MAX_BYTES).unwrap_or_default();
        let names = cinder_ui::hostile::check(d.clone());
        if !names.is_empty() {
            refused.push(format!("{}: {}", d.id, names.join("; ")));
            continue;
        }
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        files.sort();
        put(&Theme {
            d,
            builtin: false,
            conf,
            files,
        });
    }
    // Palettes are compared with each other: one cover for all.
    cinder_ui::samples::play(0);
    let mut pal_json = Vec::new();
    let cinder = DataLook::default();
    for p in &pals {
        for (screen, (sid, _)) in SCREENS.iter().enumerate().take(2) {
            for (night, mode) in [(false, "day"), (true, "night")] {
                let s = Shot {
                    screen,
                    huge: false,
                    crop: false,
                    night,
                    sample: 0,
                };
                let path = shots.join(format!("palettes/{}/{sid}-big-{mode}.png", p.p.id));
                shot(&f, &cinder, &p.p.tokens, s, &path);
            }
        }
        pal_json.push(format!(
            "{{\"id\":{},\"name\":{},\"builtin\":{},\"light\":{},\"accent\":{},{},\"conf\":{}}}",
            json_str(&p.p.id),
            json_str(&p.p.name),
            p.builtin,
            light(&p.p.tokens),
            p.p.tokens.accent.is_some(),
            modes(&p.p.tokens),
            json_str(&p.conf),
        ));
    }
    let screens: Vec<String> = SCREENS
        .iter()
        .enumerate()
        .map(|(i, (id, name))| {
            let (id, name, pictures) = (json_str(id), json_str(name), i < GALLERY);
            format!("{{\"id\":{id},\"name\":{name},\"pictures\":{pictures}}}")
        })
        .collect();
    let site = format!(
        "{{\"cinder\":{},\n\"screens\":[{}],\n\"themes\":[\n{}],\n\"palettes\":[\n{}]}}\n",
        json_str(version()),
        screens.join(","),
        theme_json.join(",\n"),
        pal_json.join(",\n"),
    );
    std::fs::write(out.join("site.json"), site).expect("write site.json");
    std::fs::write(out.join("keys.json"), cinder_ui::keys::json()).expect("write keys.json");
    std::fs::write(out.join("settings.json"), cinder_ui::settings_keys::json())
        .expect("write settings.json");
    cinder_ui::look::set_active(DataLook::default());
    for r in &refused {
        println!("REFUSED  {r}");
    }
    i32::from(!refused.is_empty())
}
