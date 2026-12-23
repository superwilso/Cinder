//! Settings ▸ System ▸ About: how many options are installed, the Licences page, and Save a bug
//! report (the shell saves it, `cinder-home/src/report.h`; here is what it says).

use crate::licence_list::{PARTS, RUST_COUNT, RUST_LICENCES};
use cinder_core::{net, report_clean};
use cinder_ui::i18n::text;
use cinder_ui::set5::{Kind, Row};
use std::ffi::{c_char, c_int};
use std::sync::atomic::{AtomicI32, Ordering};

/// cinder.h `CINDER_ACT_BUG_REPORT`.
pub const ACT_REPORT: i32 = 77;

/// The installer's own list of options, so this page has none of its own to keep.
const CATALOGUE: &str = include_str!("../../../cinder-home/deploy/components.conf");
/// What the installer wrote on the drive.
const CONF: &str = "/contents/cinder_components.conf";

static OPTIONS: AtomicI32 = AtomicI32::new(-1);
/// The last report's `CINDER_REPORT_*`, or -1: none since the page was opened.
static REPORT: AtomicI32 = AtomicI32::new(-1);

const SAVING: i32 = 4;

/// How many options `conf` has switched on: a box ticked, or a choice off its default. The
/// languages and the build channel are not options anyone would count. None: `conf` is not that
/// file.
fn count(conf: &str) -> Option<usize> {
    let mut known = false;
    let mut on = 0;
    for line in CATALOGUE.lines() {
        // `id | VARNAME | type | default | title`; the indented lines under one are its words.
        if line.starts_with([' ', '#', '[']) {
            continue;
        }
        let f: Vec<&str> = line.split('|').map(str::trim).collect();
        let [_, var, kind, default, _] = f[..] else {
            continue;
        };
        let Some(value) = net::component(conf, var) else {
            continue;
        };
        known = true;
        if var.starts_with("CINDER_LANG_") || var == "CINDER_CHANNEL" {
            continue;
        }
        on += usize::from(match kind {
            "bool" => value == "1",
            _ => value != default,
        });
    }
    known.then_some(on)
}

fn read(path: &str) {
    let n = std::fs::read_to_string(path)
        .ok()
        .and_then(|c| count(&c))
        .map_or(-1, |n| n as i32);
    OPTIONS.store(n, Ordering::Relaxed);
}

/// The page opens: read the file again, off the screen's thread, and forget the last report.
pub fn opened() {
    // Only the screen's thread and the report's write it, and the report's write is its last word.
    if REPORT.load(Ordering::Relaxed) != SAVING {
        REPORT.store(-1, Ordering::Relaxed);
    }
    std::thread::spawn(|| {
        read(CONF);
        crate::wifi::touch();
    });
}

/// None: the file is missing or unreadable, and the row is left out.
pub fn options() -> Option<usize> {
    usize::try_from(OPTIONS.load(Ordering::Relaxed)).ok()
}

/// What the Save row says after a tap: it replaces "Logs, to the drive root".
pub fn report_line() -> Option<&'static str> {
    Some(match REPORT.load(Ordering::Relaxed) {
        0 => text("Saved to cinder_reports. Look through it before you share it: it can name your songs and networks."),
        1 => text("Not saved: not enough space on the drive."),
        2 => text("Not saved: a computer is using the drive."),
        3 => text("Not saved: the drive could not be written."),
        SAVING => text("Saving the report…"),
        _ => return None,
    })
}

/// Cinder's own licence, each part on the player, the Rust libraries, and where the texts are.
pub fn licence_rows() -> Vec<Row> {
    let row = |label: String, sub: &str, kind| Row {
        label,
        sub: sub.to_string(),
        kind,
    };
    let note = |words: String| row(words, "", Kind::Note);
    let mut rows = vec![note("Cinder: PolyForm Noncommercial 1.0.0".to_string())];
    rows.extend(
        PARTS
            .iter()
            .map(|(name, licence)| row(name.to_string(), licence, Kind::Info(String::new()))),
    );
    rows.push(note(cinder_ui::ui_format!(
        "Rust libraries: {n}, under {list}",
        n = RUST_COUNT,
        list = RUST_LICENCES
    )));
    rows.push(note(
        text("The full texts are in cinder-extras.zip on the release page.").to_string(),
    ));
    rows
}

/// The shell's report has been saved, is being saved, or could not be (`CINDER_REPORT_*`).
#[no_mangle]
pub extern "C" fn cinder_report_done(result: c_int) {
    REPORT.store(result, Ordering::Relaxed);
    crate::wifi::touch();
}

/// One file of the report: `src` with its private parts taken out, written to `dst`. 0: not done,
/// and the report goes without it.
///
/// # Safety
/// `src` and `dst` are NUL-terminated strings or null.
#[no_mangle]
pub unsafe extern "C" fn cinder_report_clean(
    src: *const c_char,
    dst: *const c_char,
    kernel_lines: c_int,
) -> c_int {
    let (src, dst) = (crate::words(src), crate::words(dst));
    c_int::from(report_clean::clean_file(&src, &dst, kernel_lines != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::{self, Group, What};

    #[test]
    fn options_are_counted_from_the_drive_s_file() {
        let conf = "CINDER_LANG_EN=1\nCINDER_LANG_ZH_CN=1\nCINDER_SEARCH=1\nCINDER_SENSME=0\n\
                    CINDER_VOLTABLE=wm1a\nCINDER_CHAIN=default\nCINDER_CHANNEL=dev\nOTHER=1\n";
        assert_eq!(count(conf), Some(2));
        assert_eq!(count("CINDER_SEARCH=0\n"), Some(0));
        assert_eq!(count(""), None);
        assert_eq!(count("\u{1}\u{2} not = a conf\n"), None);
    }

    /// Every option the installer can write is one this reads.
    #[test]
    fn the_catalogue_is_read_whole() {
        let all = CATALOGUE
            .lines()
            .filter(|l| l.split('|').count() == 5 && !l.starts_with([' ', '#', '[']));
        assert!(all.count() > 15);
    }

    fn about_rows() -> (Vec<Row>, Vec<What>) {
        prefs::rows(Group::About, &Default::default(), None)
    }

    #[test]
    fn about_has_the_count_only_when_the_file_was_read() {
        let _turn = crate::settings::fresh();
        let dir = std::env::temp_dir().join(format!("cinder-about-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conf = dir.join("conf");
        std::fs::write(&conf, "CINDER_SEARCH=1\nCINDER_FM=1\n").unwrap();
        read(conf.to_str().unwrap());
        let row = |label: &str| about_rows().0.into_iter().find(|r| r.label == label);
        assert_eq!(
            row("Options installed").unwrap().kind,
            Kind::Info("2".into())
        );
        read("/no/such/file");
        assert!(row("Options installed").is_none());
        assert!(row("Licences").is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_report_row_says_how_it_went() {
        let _turn = crate::settings::fresh();
        let row = || {
            let (rows, acts) = about_rows();
            let at = acts.iter().position(|a| *a == What::Do(ACT_REPORT, false));
            rows[at.unwrap()].sub.clone()
        };
        cinder_report_done(-1);
        assert_eq!(row(), "Logs, to the drive root");
        let want = [
            "Saved to cinder_reports. Look through",
            "Not saved: not enough space",
            "Not saved: a computer is using",
            "Not saved: the drive could not be written",
            "Saving the report",
        ];
        for (code, want) in want.iter().enumerate() {
            cinder_report_done(code as c_int);
            assert!(row().starts_with(want), "{code}: {}", row());
        }
        cinder_report_done(-1);
        let tap = prefs::choose(What::Do(ACT_REPORT, false), 0, &Default::default());
        assert_eq!(tap.1, ACT_REPORT);
    }

    #[test]
    fn the_licences_page_names_cinder_every_part_and_the_texts() {
        let rows = licence_rows();
        assert!(rows[0].label.contains("PolyForm Noncommercial 1.0.0"));
        assert_eq!(rows.len(), PARTS.len() + 3);
        assert!(rows.iter().all(|r| !r.label.contains("rescue")));
        assert!(rows.last().unwrap().label.contains("cinder-extras.zip"));
    }
}
