#!/usr/bin/env python3
"""A language added later is data: in a copy of the tree, add a made-up menu language (a few strings,
a font) and a made-up script for song names (two fonts, a licence), run tools/generate_locales.py,
and see that only their own files and generated ones changed."""
import importlib.util
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = "player/cinder-ui"
NEEDED = [
    "tools/generate_locales.py",
    "tools/third_party_licenses.py",
    f"{UI}/locales",
    f"{UI}/assets/fonts",
    f"{UI}/src",
    "player/cinder-ffi/src",
    "player/cinder-app5/src",
    "player/cinder-core/src",
    "cinder-home/deploy/components.conf",
    "cinder-home/deploy/parts.list",
]


def snapshot(top):
    return {p.relative_to(top).as_posix(): p.read_bytes() for p in top.rglob("*") if p.is_file()}


with tempfile.TemporaryDirectory() as temp:
    top = Path(temp)
    for name in NEEDED:
        (top / name).parent.mkdir(parents=True, exist_ok=True)
        (shutil.copytree if (ROOT / name).is_dir() else shutil.copy)(ROOT / name, top / name)
    before = snapshot(top)

    (top / UI / "locales/xx.json").write_text(
        json.dumps({"Settings": "Xettings", "Added to {name}": "{name} xx"}), encoding="utf8"
    )
    registry = top / UI / "locales/languages.json"
    langs = json.loads(registry.read_text(encoding="utf8"))
    langs.append(
        {"tag": "xx", "id": "Madeup", "name": "Xx", "english": "Madeup", "word": "Xxx", "font": "MadeUp.ttf"}
    )
    registry.write_text(json.dumps(langs), encoding="utf8")
    shutil.copy(top / UI / "assets/fonts/HankenGrotesk-Regular.ttf", top / UI / "assets/fonts/MadeUp.ttf")

    script_fonts = top / UI / "assets/fonts/script"
    for name in ("Made-Regular.ttf", "Made-Bold.ttf"):
        shutil.copy(script_fonts / "NotoSansHebrew-Regular.ttf", script_fonts / name)
    (script_fonts / "Made-OFL.txt").write_text("a licence", encoding="utf8")
    registry = top / UI / "locales/scripts.json"
    named = json.loads(registry.read_text(encoding="utf8"))
    named.append(
        {"id": "font-madeup", "name": "Song names in Madeup", "about": "Draws them.", "ranges": ["0700-074F"],
         "regular": "Made-Regular.ttf", "bold": "Made-Bold.ttf", "family": "Made Sans",
         "notice": "Made-OFL.txt", "licence": "OFL-1.1"}
    )
    registry.write_text(json.dumps(named), encoding="utf8")

    for args in ([], ["--check"]):
        subprocess.run([sys.executable, "-B", str(top / "tools/generate_locales.py"), *args], check=True)
    after = snapshot(top)

    changed = {name for name in before.keys() | after.keys() if before.get(name) != after.get(name)}
    data = {f"{UI}/locales/languages.json", f"{UI}/locales/xx.json", f"{UI}/assets/fonts/MadeUp.ttf",
            f"{UI}/locales/scripts.json"}
    data |= {f"{UI}/assets/fonts/script/Made{end}" for end in ("-Regular.ttf", "-Bold.ttf", "-OFL.txt")}
    generated = {
        f"{UI}/src/text/scripts.rs",
        f"{UI}/locales/xx.words",
        f"{UI}/src/i18n_catalog.rs",
        "cinder-home/deploy/parts.list",
        "cinder-home/deploy/components.conf",
    }
    assert changed == data | generated, sorted(changed ^ (data | generated))
    parts = after["cinder-home/deploy/parts.list"].decode()
    assert "\nMadeUp.ttf lang-xx=0\n" in parts and "\nxx.words lang-xx=0\n" in parts, parts
    assert b"lang-xx | CINDER_LANG_XX | bool | 0 |" in after["cinder-home/deploy/components.conf"]
    assert after[f"{UI}/locales/xx.words"] == b"Added to {name}\t{name} xx\nSettings\tXettings\n"
    # The app's code holds no translated word of it, and no macro arm for it.
    assert b"Xettings" not in after[f"{UI}/src/i18n_catalog.rs"]
    conf = after["cinder-home/deploy/components.conf"]
    assert b"font-madeup | CINDER_FONT_MADEUP | bool | 0 | Song names in Madeup" in conf
    for row in ("\nMade-Regular.ttf font-madeup=0\n", "\nMade-Bold.ttf font-madeup=0\n"):
        assert row in parts, parts
    library = next(line for line in parts.splitlines() if line.startswith("libcinder_shape.so "))
    assert library.endswith(" font-madeup=0"), library
    table = after[f"{UI}/src/text/scripts.rs"]
    assert f"0x0700..=0x074F => Some({len(named) - 1})".encode() in table
    assert f"[[Part; 2]; {len(named)}]".encode() in table
    # The licence page's list takes the new font from the same file (it is made with cargo).
    spec = importlib.util.spec_from_file_location("licences", top / "tools/third_party_licenses.py")
    licences = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(licences)
    assert ("Made Sans", f"{UI}/assets/fonts/script/Made-OFL.txt", "OFL-1.1") in licences.PARTS
    print("OK: a new language and a new script changed only their own files and generated ones")
