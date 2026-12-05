//! cinder-installer — install, update or remove Cinder on a Sony NW-A50-series Walkman.
//!
//! WHAT IT DOES
//!   1. finds the player's storage (it mounts as a plain USB drive)
//!   2. reads what is already on it, from the device's own install log
//!   3. asks which optional components to install — the catalogue is embedded from
//!      cinder-home/deploy/components.conf, so it can never drift from what the device installer
//!      actually understands
//!   4. writes the answers as cinder_components.conf and copies the staged files to the drive root
//!   5. writes the chosen package as NW_WM_FW.UPG
//!   6. tells the player to reboot into its updater, which applies the package
//!
//! HOW STEP 6 DIFFERS BY PLATFORM. It is one vendor SCSI command either way (see
//! `stage::trigger_fw_upgrade`): Windows sends it through SCSI pass-through on a volume handle,
//! which needs administrator; Linux sends it through `SG_IO`, which needs root. Neither ships any
//! part of Sony's updater any more. On macOS it cannot be sent at all and the installer says so
//! instead of inventing a step. There is NO update entry in the player's own menus on this
//! generation; a host has to trigger it.
//!
//! TWO FRONT ENDS, one core. `web` is a page in the browser, served to this computer alone, and is
//! what opens on every OS when the installer is started without an action (a double-click); see
//! its module docs for why a page. `console` is the text one: `--console`, `--yes`, and every
//! action flag. Both drive `stage`, so there is one implementation of what an install actually is.

#[cfg(any(test, target_os = "macos"))]
mod bot;
mod catalogue;
mod console;
mod device;
mod livemap;
mod llusbdac;
mod payload;
mod recover;
mod release;
mod report;
mod sony_tables;
mod stage;
mod survey;
mod web;

pub use payload::CATALOGUE;

/// The channels this installer carries, for the banners: "stable", or "stable + dev".
pub fn channels() -> String {
    payload::CHANNELS
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(" + ")
}

use stage::Action;
use std::path::PathBuf;

/// This installer's own version, for the stamp it leaves on the player and the release check.
/// An edge build (.github/workflows/edge.yml) sets CINDER_EDGE_VERSION to `<version>-edge.<commit>`,
/// so a report from a tester names the commit they ran.
pub const VERSION: &str = match option_env!("CINDER_EDGE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

fn help() {
    println!("cinder-installer {VERSION} — channels {}", channels());
    println!();
    println!("USAGE:  cinder-installer [options] [<drive or mount point>]");
    println!();
    println!("  --install        install Cinder (default when the player has none)");
    println!("  --update         reinstall, keeping the component choices already on the player");
    println!("  --uninstall      put the stock Sony player back");
    println!("  --check          ask GitHub whether a newer release exists, then exit");
    println!("  --clean          delete the staged payload files left in the player's root");
    println!("  --report         save cinder-report.txt (the player's logs) to attach to an issue");
    println!(
        "  --survey         read-only survey of the player for a model Cinder does not run on yet;"
    );
    println!("                   run it, wait for the player to restart, run it again to collect");
    println!("  --survey-full    the same, also copying Sony's audio/Bluetooth/USB libraries (only if asked)");
    println!("  --dry-run        walk the whole flow, write nothing, flash nothing");
    println!("  -y, --yes        no questions: take the saved or default answers and go");
    println!("  --console        use the text interface instead of the page in your browser");
    println!("  --gui            open the page in your browser (the default with no action)");
    println!();
    println!("  To try the page WITHOUT touching a player:  cinder-installer --gui --dry-run");
    println!("  -h, --help       this help");
    println!();
    if cfg!(windows) {
        println!("  The last step is a raw SCSI passthrough — NEEDS ADMINISTRATOR.");
    } else if cfg!(target_os = "linux") {
        println!("  The last step is a raw SCSI passthrough — NEEDS ROOT (run with sudo).");
    } else {
        println!("  This platform can stage files but cannot send the upgrade command;");
        println!("  finish from Linux or Windows. The player has no update menu.");
    }
}

/// Payload problems that make this binary unable to do its job at all.
fn check_payload() -> Result<(), i32> {
    // Stable is the one that must be complete; the developer build is only embedded when it is.
    let missing = payload::CHANNELS[0].missing;
    if !missing.is_empty() {
        eprintln!("\nERROR: this build is incomplete — the following payload files were missing");
        eprintln!("when it was compiled:");
        for m in missing {
            eprintln!("    {m}");
        }
        eprintln!("\nFetch the last release's:  tools/fetch_payload.sh");
        eprintln!("or build them:             cinder-home/build.sh stable");
        eprintln!("                           cinder-home/tools/pack_upg.sh stable");
        return Err(2);
    }
    Ok(())
}

fn load_catalogue() -> Result<Vec<catalogue::Comp>, i32> {
    let Some(text) = CATALOGUE else {
        eprintln!("ERROR: no component catalogue embedded (deploy/components.conf missing).");
        return Err(2);
    };
    let mut comps = catalogue::parse_catalogue(text).map_err(|e| {
        eprintln!("ERROR: {e}");
        2
    })?;
    payload::fit_catalogue(&mut comps);
    Ok(comps)
}

/// Ask GitHub, print the answer. `--check` exists so the question can be asked without going
/// anywhere near a plugged-in player.
fn check_for_updates() -> i32 {
    println!("Installed here: {VERSION}");
    println!("Asking {} ...", release::LATEST_URL);
    match release::latest() {
        Ok(r) if release::is_newer(&r.tag, VERSION) => {
            println!("\n  A newer release is out: {} ({})", r.tag, r.name);
            println!("  {}", r.url);
            0
        }
        Ok(r) => {
            println!("\n  Up to date. The latest release is {}.", r.tag);
            0
        }
        Err(e) => {
            eprintln!("\n  Could not check: {e}");
            eprintln!("  This does not affect installing — the payload is embedded in this file.");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut explicit: Option<PathBuf> = None;
    let mut assume_yes = false;
    let mut action: Option<Action> = None;
    let mut force_console = false;
    let mut force_gui = false;
    let mut clean = false;
    let mut report = false;
    let mut survey = false;
    let mut survey_full = false;
    let mut dry = false;

    for a in &args {
        match a.as_str() {
            "-y" | "--yes" => assume_yes = true,
            "--console" | "--text" => force_console = true,
            "--clean" => clean = true,
            "--report" => report = true,
            "--survey" => survey = true,
            "--survey-full" => {
                survey = true;
                survey_full = true;
            }
            "--dry-run" | "--dry" => dry = true,
            "--gui" => force_gui = true,
            "--install" => action = Some(Action::Install),
            "--update" => action = Some(Action::Update),
            "--uninstall" | "--remove" => action = Some(Action::Uninstall),
            "--check" | "--check-updates" => std::process::exit(check_for_updates()),
            "-h" | "--help" => {
                help();
                return;
            }
            "-V" | "--version" => {
                println!("cinder-installer {VERSION} (channels {})", channels());
                return;
            }
            other if other.starts_with('-') => {
                eprintln!("unknown option: {other}");
                help();
                std::process::exit(2);
            }
            other => explicit = Some(PathBuf::from(other)),
        }
    }

    // The page is the right default for someone who downloaded the installer and double-clicked
    // it, on any OS; anything that names what to do (an action, --yes, a drive) is a script or a
    // person at a terminal, and gets the text front end it asked for.
    let want_page = force_gui
        || (!force_console
            && !assume_yes
            && !clean
            && !report
            && !survey
            && action.is_none()
            && explicit.is_none());

    if let Err(rc) = check_payload() {
        std::process::exit(rc);
    }
    let comps = match load_catalogue() {
        Ok(c) => c,
        Err(rc) => std::process::exit(rc),
    };
    if want_page {
        std::process::exit(web::serve(dry));
    }
    println!("Cinder installer {VERSION} — channels {}", channels());

    // ── locate the player ──
    let target = match explicit {
        Some(p) => {
            if !p.is_dir() {
                eprintln!("ERROR: {} is not a directory.", p.display());
                std::process::exit(1);
            }
            if !device::looks_like_walkman(&p) && !assume_yes && !console::confirm_odd_target(&p) {
                return;
            }
            p
        }
        None => {
            let found = device::find_players();
            match found.len() {
                0 => {
                    eprintln!("\nERROR: no Walkman found.");
                    eprintln!("  Connect the player by USB and set it to mass-storage mode, then");
                    eprintln!(
                        "  run this again. If it is mounted somewhere unusual, pass the path:"
                    );
                    if cfg!(windows) {
                        eprintln!("      cinder-installer D:\\");
                    } else {
                        eprintln!("      cinder-installer /media/you/WALKMAN");
                    }
                    std::process::exit(1);
                }
                1 => found[0].clone(),
                _ => match console::choose_player(&found) {
                    Some(p) => p,
                    None => std::process::exit(1),
                },
            }
        }
    };

    if clean {
        std::process::exit(console::clean(&target));
    }
    if report {
        std::process::exit(report::cli(&target));
    }
    if survey {
        std::process::exit(survey::cli(&target, survey_full, dry));
    }

    // With no explicit action, do what the player's state implies: update what is there, install
    // what is not. Removal is never implied — it is always asked for by name.
    let action = action.unwrap_or_else(|| {
        if device::read_installed(&target, &stage::payload_names()).present() {
            Action::Update
        } else {
            Action::Install
        }
    });

    std::process::exit(console::run(comps, target, action, assume_yes, dry));
}
