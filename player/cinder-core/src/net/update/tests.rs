//! The update's checks, with a key made here and the computer's own openssl, tar and sha256sum.

use super::*;
use std::fs;
use std::path::PathBuf;

type Files = Result<Vec<(String, String)>, String>;

/// A release as it lies on GitHub (`site`), and the folder the player downloads into (`dir`).
struct Release {
    root: PathBuf,
    key: String,
}

fn run(dir: &Path, sh: &str) {
    let out = Command::new("sh")
        .arg("-ec")
        .arg(sh)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{sh}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

impl Release {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("cinder-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("site/cinder-home/dist/stable")).unwrap();
        fs::create_dir_all(root.join("dir")).unwrap();
        run(
            &root.join("site"),
            "cd cinder-home/dist/stable; echo app >cinder-home; echo pkg >cinder_home_install.upg; echo ip >wifi-dhcp.sh
             echo mine >cinder_components.conf; cd ../../..
             { echo tag v0.5.0; sha256sum cinder-home/dist/stable/*; } >PAYLOAD.sha256
             openssl genpkey -algorithm ed25519 -out ../k 2>/dev/null
             openssl pkey -in ../k -pubout -out ../pub",
        );
        let r = Release {
            key: fs::read_to_string(root.join("pub")).unwrap(),
            root,
        };
        r.sign();
        r.pack();
        r
    }
    fn site(&self, sh: &str) {
        run(&self.root.join("site"), sh);
    }
    fn sign(&self) {
        self.site(
            "openssl pkeyutl -sign -rawin -inkey ../k -in PAYLOAD.sha256 -out PAYLOAD.sha256.sig",
        );
    }
    fn pack(&self) {
        self.site("tar -czf cinder-payload.tar.gz -C cinder-home/dist stable");
    }
    /// The update to `tag`: what would be installed, and the files asked for.
    fn fetch(&self, tag: &str) -> (Files, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let get = |name: &str, to: &Path| {
            asked.borrow_mut().push(name.to_string());
            Ok(match fs::copy(self.root.join("site").join(name), to) {
                Ok(_) => 200,
                Err(_) => 404,
            })
        };
        let r = fetch(
            &self.root.join("dir"),
            &self.key,
            (tag, "stable", false),
            &get,
            &mut |_| {},
        );
        (r, asked.into_inner())
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_signed_release_is_taken() {
    let r = Release::new("good");
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        r.fetch("v0.5.0").0.unwrap(),
        [
            pair("cinder-home", "cinder-home"),
            pair("wifi-dhcp.sh", "cinder-wifi-dhcp.sh"),
            pair("cinder_home_install.upg", "NW_WM_FW.UPG")
        ],
        "the player's own choices stay, and the package goes to the drive after its files"
    );
}

/// Refused before the archive is fetched.
fn refused(r: &Release, tag: &str, why: &str) {
    let (got, asked) = r.fetch(tag);
    assert_eq!(got, Err(unsigned()), "{why}");
    assert!(
        !asked.contains(&ARCHIVE.to_string()),
        "{why}: the archive was fetched"
    );
}

#[test]
fn a_release_the_maintainer_did_not_sign_is_refused() {
    let r = Release::new("list");
    refused(
        &r,
        "v0.5.1",
        "an older signed release, passed off as a newer one",
    );
    r.site("echo >>PAYLOAD.sha256");
    refused(&r, "v0.5.0", "the list was changed after it was signed");
    r.site("openssl genpkey -algorithm ed25519 -out ../k 2>/dev/null");
    r.sign();
    refused(&r, "v0.5.0", "signed with somebody else's key");
    r.site("rm PAYLOAD.sha256.sig");
    refused(&r, "v0.5.0", "no signature");
}

#[test]
fn a_build_without_a_key_takes_nothing() {
    let mut r = Release::new("nokey");
    r.key = "No release key yet".into();
    refused(&r, "v0.5.0", "no key");
}

#[test]
fn a_file_the_signed_list_does_not_vouch_for_stops_the_update() {
    let r = Release::new("files");
    r.site("echo evil >cinder-home/dist/stable/cinder-home");
    r.pack();
    assert_eq!(r.fetch("v0.5.0").0, Err(damaged(())), "changed");
    r.site("rm cinder-home/dist/stable/cinder-home");
    r.pack();
    let _ = fs::remove_dir_all(r.root.join("dir/stable"));
    assert_eq!(r.fetch("v0.5.0").0, Err(damaged(())), "missing");
    r.site("echo app >cinder-home/dist/stable/cinder-home; echo evil >cinder-home/dist/stable/cinder-guard.sh");
    r.pack();
    let files = r.fetch("v0.5.0").0.unwrap();
    assert!(
        files.iter().all(|(name, _)| name != "cinder-guard.sh"),
        "extra: {files:?}"
    );
}

/// Every file installer/build.rs stages from dist/ goes to the drive under the same name here,
/// so the player's update and the PC's install put down the same files.
#[test]
fn the_player_stages_what_the_installer_stages() {
    let build = include_str!("../../../../../installer/build.rs");
    let table = &build[build.find("const FILES").unwrap()..];
    let table = &table[..table.find("];").unwrap()];
    let text: String = table
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( \"", "(\""); // rustfmt splits long tuples over lines
    let mut seen = 0;
    for entry in text.split("(\"").skip(1) {
        // "dist/{ch}/FILE", "DEST", "OWNER", bool)
        let q: Vec<&str> = entry.split('"').collect();
        let Some(file) = q[0].strip_prefix("dist/{ch}/") else {
            continue; // deploy/ text, not a build output
        };
        let (dest, owner) = (q[2], q[4]);
        let w1 = owner == "fw:nw-wm1a";
        assert_eq!(stage_name(file, w1).as_deref(), Some(dest), "{file}");
        seen += 1;
    }
    assert!(seen >= 30, "read {seen} entries from build.rs");
    // The parts (deploy/parts.list), which build.rs adds from that list: any name of one, under
    // the same name, so an update started on the player takes no language away.
    for file in [
        "cinder-parts.list",
        "cinder-part-zh-CN.words",
        "cinder-part-A.otf",
    ] {
        assert_eq!(stage_name(file, false).as_deref(), Some(file), "{file}");
    }
    assert_eq!(stage_name("cinder_home_install.upg", true), None);
    assert_eq!(stage_name("cinder_home_install.nw-wm1a.upg", false), None);
    assert_eq!(stage_name("cinder_home_uninstall.upg", false), None);
    assert_eq!(
        stage_name("cinder_components.conf", false),
        None,
        "the player keeps its own"
    );
    let conf =
        "CINDER_CHANNEL=stable\n# CINDER_LLUSBDAC=0\nCINDER_LLUSBDAC=1\nCINDER_CHANNEL=dev\n";
    assert_eq!(component(conf, "CINDER_CHANNEL").as_deref(), Some("dev"));
    assert_eq!(component(conf, "CINDER_LLUSBDAC").as_deref(), Some("1"));
    assert_eq!(component(conf, "CINDER_WIFI"), None);
}

/// An old package that cannot be removed stops the update with every file as it was: beside new
/// files it would install a mix. One that is not there is no reason to stop.
#[test]
fn an_old_package_that_stays_stops_the_update_before_any_file() {
    let r = Release::new("place");
    let (from, drive) = (r.root.join("new"), r.root.join("drive"));
    fs::create_dir_all(&from).unwrap();
    // A folder of that name with something in it is one no user, root included, can unlink.
    fs::create_dir_all(drive.join(PACKAGE).join("x")).unwrap();
    fs::write(drive.join("app"), "old").unwrap();
    let files = || vec![("app".into(), "app".into()), ("pkg".into(), PACKAGE.into())];
    let fill = || {
        fs::write(from.join("app"), "new").unwrap();
        fs::write(from.join("pkg"), "new").unwrap();
    };
    fill();
    assert_eq!(
        place(&from, &drive, files()),
        Err("Cannot remove the old package".into())
    );
    assert_eq!(fs::read(drive.join("app")).unwrap(), b"old");

    fs::remove_dir_all(drive.join(PACKAGE)).unwrap();
    for _ in 0..2 {
        fill();
        assert_eq!(place(&from, &drive, files()), Ok(())); // none there, then an old one
        assert_eq!(fs::read(drive.join("app")).unwrap(), b"new");
        assert_eq!(fs::read(drive.join(PACKAGE)).unwrap(), b"new");
    }
}

#[test]
fn an_update_without_the_install_choices_is_refused() {
    let r = Release::new("choices");
    let conf = r.root.join("cinder_components.conf");
    let path = conf.to_str().unwrap();
    assert!(choices(path).is_err(), "no file");
    fs::write(&conf, "# cut off before the first choice\n").unwrap();
    assert!(choices(path).is_err(), "no choice in it");
    fs::write(&conf, "# channel: stable\nCINDER_WIFI=1\n").unwrap();
    assert_eq!(
        component(&choices(path).unwrap(), "CINDER_WIFI").as_deref(),
        Some("1")
    );
}
