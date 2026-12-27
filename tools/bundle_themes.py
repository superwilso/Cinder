#!/usr/bin/env python3
"""bundle_themes.py [--check]: pack player/cinder-ui/themes-bundle/ (ordinary theme folders) into
player/cinder-ui/assets/themes.zip, the installer's "Themes bundle" (deploy/parts.list).
--check fails when the zip does not hold what the folders do."""
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "player/cinder-ui/themes-bundle"
ZIP = ROOT / "player/cinder-ui/assets/themes.zip"

files = {p.relative_to(SRC).as_posix(): p.read_bytes() for p in sorted(SRC.glob("*/*")) if p.is_file()}
if "--check" in sys.argv[1:]:
    with zipfile.ZipFile(ZIP) as z:
        held = {i.filename: z.read(i) for i in z.infolist()}
    if held != files:
        differ = sorted(n for n in held.keys() | files.keys() if held.get(n) != files.get(n))
        sys.exit(f"FAIL: {ZIP.name} is not themes-bundle/ ({', '.join(differ[:5])}): run tools/bundle_themes.py")
    print(f"OK: {ZIP.name} holds the {len({n.split('/')[0] for n in files})} themes of themes-bundle/")
else:
    with zipfile.ZipFile(ZIP, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, body in files.items():
            # One date, so the same folders give the same file.
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), body, zipfile.ZIP_DEFLATED, 9)
    print(f"{ZIP.relative_to(ROOT)}: {len(files)} files, {ZIP.stat().st_size // 1024} KB")
