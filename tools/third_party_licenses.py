#!/usr/bin/env python3
"""third_party_licenses.py: every licence text the released programs have to carry, as one file.

    python3 tools/third_party_licenses.py OUT.txt     exit 1 if a source is missing

From the notices in this tree, then the Rust crates the programs link (their own licence files, from
cargo's downloads: `cargo fetch` first). The same text is printed once, with every name it covers.
"""
import json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# (what it covers, file)
PARTS = [
    ("Cinder", "LICENSE"),
    ("The Wi-Fi option: what is in it", "wifi/NOTICE"),
    ("The Wi-Fi option, wifi/ itself, and the Linux kernel modules", "wifi/LICENSE"),
    ("wpa_supplicant", "wifi/licenses/wpa_supplicant.txt"),
    ("iw", "wifi/licenses/iw.txt"),
    ("curl", "wifi/licenses/curl.txt"),
    ("popt", "wifi/licenses/popt.txt"),
    ("OpenSSL", "wifi/licenses/openssl.txt"),
    ("libsodium", "wifi/licenses/libsodium.txt"),
    ("Shairport Sync, tinysvcmdns, tinyhttp, the ALAC decoder", "wifi/licenses/shairport-sync.txt"),
    ("nqptp", "wifi/licenses/nqptp.txt"),
    ("libnl, libnl-tiny, libconfig, libgcrypt, libgpg-error, libplist, alsa-lib, FFmpeg, libusb",
     "wifi/licenses/LGPL-2.1.txt"),
    ("The kernel option", "kernel/LICENSE"),
    ("fdk-aac", "cinder-aac/NOTICE.fdk-aac"),
    ("libldac", "cinder-aac/NOTICE.libldac"),
    ("dr_flac", "cinder-home/third_party/dr_flac/LICENSE"),
    ("minimp3", "cinder-home/third_party/minimp3/LICENSE"),
    ("cinder-rescue: mediatek_flash_tool", "rescue/LICENSE-mediatek_flash_tool"),
    ("Cinder Hans UI", "player/cinder-ui/assets/fonts/CinderHansUI-OFL.txt"),
    ("Hanken Grotesk", "player/cinder-ui/assets/fonts/HankenGrotesk-OFL.txt"),
    ("JetBrains Mono", "player/cinder-ui/assets/fonts/JetBrainsMono-OFL.txt"),
    ("Cinder Serif (from Source Serif 4)", "player/cinder-ui/assets/fonts/CinderSerif-OFL.txt"),
    ("Zilla Slab", "player/cinder-ui/assets/fonts/ZillaSlab-OFL.txt"),
    ("Barlow Condensed", "player/cinder-ui/assets/fonts/BarlowCondensed-OFL.txt"),
    ("Atkinson Hyperlegible", "player/cinder-ui/assets/fonts/AtkinsonHyperlegible-OFL.txt"),
    ("Nunito", "player/cinder-ui/assets/fonts/Nunito-OFL.txt"),
    ("Pixelify Sans", "player/cinder-ui/assets/fonts/PixelifySans-OFL.txt"),
]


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
    for name, f in PARTS:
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
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
