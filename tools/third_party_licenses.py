#!/usr/bin/env python3
"""third_party_licenses.py: every licence text the released programs have to carry, as one file.

    python3 tools/third_party_licenses.py OUT.txt     exit 1 if a source is missing
    python3 tools/third_party_licenses.py             write the player's Licences page list
    python3 tools/third_party_licenses.py --check     fail if that list is stale (CI runs this)

From the notices in this tree, then the Rust crates the programs link (their own licence files, from
cargo's downloads: `cargo fetch` first). The same text is printed once, with every name it covers.
"""
import json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# (what it covers, file, licence[, name on the player's page]). The licence name is what the page
# Settings ▸ System ▸ About ▸ Licences shows: read the file before changing one. None: not a row there
# (Cinder has its own line, the notice is no part, and cinder-rescue is not on the player).
PARTS = [
    ("Cinder", "LICENSE", None),
    ("The Wi-Fi option: what is in it", "wifi/NOTICE", None),
    ("The Wi-Fi option, wifi/ itself, and the Linux kernel modules", "wifi/LICENSE", "GPL-2.0",
     "Wi-Fi option and its kernel modules"),
    ("wpa_supplicant", "wifi/licenses/wpa_supplicant.txt", "BSD-3-Clause"),
    ("iw", "wifi/licenses/iw.txt", "ISC"),
    ("curl", "wifi/licenses/curl.txt", "curl (MIT-style)"),
    ("popt", "wifi/licenses/popt.txt", "MIT"),
    ("OpenSSL", "wifi/licenses/openssl.txt", "Apache-2.0"),
    ("libsodium", "wifi/licenses/libsodium.txt", "ISC"),
    ("Shairport Sync, tinysvcmdns, tinyhttp, the ALAC decoder", "wifi/licenses/shairport-sync.txt",
     "MIT and BSD", "Shairport Sync, tinysvcmdns, tinyhttp, ALAC decoder"),
    ("nqptp", "wifi/licenses/nqptp.txt", "GPL-2.0"),
    ("libnl, libnl-tiny, libconfig, libgcrypt, libgpg-error, libplist, alsa-lib, FFmpeg, libusb",
     "wifi/licenses/LGPL-2.1.txt", "LGPL-2.1",
     "libnl, libnl-tiny, libconfig, libgcrypt, libgpg-error, libplist, alsa-lib, FFmpeg"),
    ("The kernel option", "kernel/LICENSE", "GPL-2.0", "Kernel option"),
    ("fdk-aac", "cinder-aac/NOTICE.fdk-aac", "Fraunhofer FDK AAC"),
    ("libldac", "cinder-aac/NOTICE.libldac", "Apache-2.0"),
    ("dr_flac", "cinder-home/third_party/dr_flac/LICENSE", "Public domain or MIT-0"),
    ("minimp3", "cinder-home/third_party/minimp3/LICENSE", "CC0-1.0"),
    ("cinder-rescue: mediatek_flash_tool", "rescue/LICENSE-mediatek_flash_tool", None),
    ("Cinder Hans UI", "player/cinder-ui/assets/fonts/CinderHansUI-OFL.txt", "OFL-1.1"),
    ("Hanken Grotesk", "player/cinder-ui/assets/fonts/HankenGrotesk-OFL.txt", "OFL-1.1"),
    ("JetBrains Mono", "player/cinder-ui/assets/fonts/JetBrainsMono-OFL.txt", "OFL-1.1"),
    ("Cinder Serif (from Source Serif 4)", "player/cinder-ui/assets/fonts/CinderSerif-OFL.txt",
     "OFL-1.1"),
    ("Zilla Slab", "player/cinder-ui/assets/fonts/ZillaSlab-OFL.txt", "OFL-1.1"),
    ("Barlow Condensed", "player/cinder-ui/assets/fonts/BarlowCondensed-OFL.txt", "OFL-1.1"),
    ("Atkinson Hyperlegible", "player/cinder-ui/assets/fonts/AtkinsonHyperlegible-OFL.txt",
     "OFL-1.1"),
    ("Nunito", "player/cinder-ui/assets/fonts/Nunito-OFL.txt", "OFL-1.1"),
    ("Pixelify Sans", "player/cinder-ui/assets/fonts/PixelifySans-OFL.txt", "OFL-1.1"),
]
# The fonts for song names in other scripts, installer options like Wi-Fi: always listed.
PARTS += [(s["family"], f"player/cinder-ui/assets/fonts/script/{s['notice']}", s["licence"])
          for s in json.loads((ROOT / "player/cinder-ui/locales/scripts.json").read_text("utf8"))]
# What the page's list is written to.
PAGE = ROOT / "player/cinder-app5/src/licence_list.rs"


def linked():
    """(how many crates the player's programs link, the licences they are used under)."""
    out = subprocess.run(
        # cinder-shape: the shaping library the song-name options bring, which the app only opens.
        ["cargo", "tree", "--locked", "-p", "cinder-app5", "-p", "cinder-shape", "-e", "normal", "--prefix", "none",
         "--target", "armv7-unknown-linux-gnueabihf", "-f", "{p}|{l}"],
        cwd=ROOT / "player", check=True, capture_output=True, text=True).stdout
    seen, names = set(), set()
    for line in filter(None, out.splitlines()):  # a blank line between the two trees
        name, expr = line.removesuffix(" (*)").split("|")
        # Cinder's own crates are the ones with a path in their name.
        if " (/" in name or name in seen:
            continue
        seen.add(name)
        # "Where there is a choice" the one most people know: MIT, then Apache-2.0, then the first.
        for part in re.split(r"\s+AND\s+", expr or "see its files"):
            choice = re.split(r"\s+OR\s+|\s*/\s*", part.strip("() "))
            names.add(next((w for w in ("MIT", "Apache-2.0") if w in choice), choice[0]))
    return len(seen), sorted(names)


def page():
    rows = sorted(((p[3] if len(p) > 3 else p[0], p[2]) for p in PARTS if p[2]),
                  key=lambda r: r[0].lower())
    count, names = linked()
    body = "".join(f"    ({json.dumps(n)}, {json.dumps(l)}),\n" for n, l in rows)
    return (
        "// Written by tools/third_party_licenses.py. Do not edit: change PARTS there and run it.\n\n"
        "/// Each part on the player and its licence, by name.\n"
        f"#[rustfmt::skip]\npub const PARTS: &[(&str, &str)] = &[\n{body}];\n\n"
        "/// The Rust libraries: how many, and the licences they are used under.\n"
        f"pub const RUST_COUNT: usize = {count};\n"
        f"pub const RUST_LICENCES: &str = {json.dumps(', '.join(names))};\n"
    )


def crates():
    """(name version, licence id, [licence files]) of every crate the three workspaces link."""
    seen = {}
    for ws in ("player", "installer", "rescue"):
        meta = json.loads(subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=ROOT / ws, check=True, capture_output=True, text=True).stdout)
        for p in meta["packages"]:
            if p["source"] is None:
                continue
            d = pathlib.Path(p["manifest_path"]).parent
            files = sorted(f for f in d.iterdir()
                           if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)", f.name))
            seen[f'{p["name"]} {p["version"]}'] = (p["license"] or "see its files", files)
    return sorted((k, *v) for k, v in seen.items())


def main(out):
    texts = {}  # the words alone -> (text, [names])
    def add(name, text):
        key = re.sub(r"\s+", " ", text).strip()
        texts.setdefault(key, (text.strip("\n"), []))[1].append(name)
    for name, f, *_ in PARTS:
        add(name, (ROOT / f).read_text())
    ids = []
    for name, lic, files in crates():
        ids.append(f"  {name}: {lic}")
        for f in files:
            add(name, f.read_text(errors="replace"))
    rule = "=" * 80
    with open(out, "w") as o:
        o.write("Cinder and the third-party software in its downloads: every licence text.\n\n"
                "Rust crates, and the licence each one names:\n" + "\n".join(ids) + "\n")
        for text, names in texts.values():
            o.write(f"\n{rule}\n{', '.join(names)}\n{rule}\n\n{text}\n")
    print(f"third_party_licenses: {len(PARTS)} parts, {len(ids)} crates, {len(texts)} texts -> {out}")


if __name__ == "__main__":
    if len(sys.argv) > 2:
        sys.exit(__doc__)
    if len(sys.argv) == 1:
        PAGE.write_text(page())
    elif sys.argv[1] == "--check":
        if not PAGE.exists() or PAGE.read_text() != page():
            sys.exit(f"{PAGE.relative_to(ROOT)} is out of date: run python3 tools/third_party_licenses.py")
    elif sys.argv[1].startswith("-"):
        sys.exit(__doc__)
    else:
        main(sys.argv[1])
