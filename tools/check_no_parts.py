#!/usr/bin/env python3
"""check_no_parts.py <app> — fail if the v0.5 player app holds what only a part should: a translation,
a language or script font, the themes bundle, or the shaping library's code (cinder-home/deploy/parts.list).
cinder-home/build.sh runs it. It catches a dependency that switched cinder-ui's `bundled-parts` or
`shape-linked` back on."""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "player/cinder-ui"
app = Path(sys.argv[1]).read_bytes()
found = []
for line in (ROOT / "cinder-home/deploy/parts.list").read_text("utf8").splitlines():
    if not line or line.startswith("#"):
        continue
    name = line.split()[0]
    if name.endswith(".words"):
        # The longest translation that is not English: compiled in, in any form, it is there.
        rows = (l.split("\t") for l in (UI / "locales" / name).read_text("utf8").split("\n") if l)
        values = [v for k, v in rows if v != k and "\\" not in v]
        probe = max(values, key=lambda v: (not v.isascii(), len(v)), default="").encode()
    elif name.endswith(".so"):
        # HarfRust's panic messages name its files: in the library, and in an app that links it.
        probe = b"harfrust"
        if probe not in (ROOT / "cinder-home" / name).read_bytes():
            sys.exit(f"FAIL: {name} does not say {probe!r}: this check no longer sees the library's code")
    else:
        dirs = [UI / "assets/fonts", UI / "assets/fonts/script", UI / "assets"]
        path = next(d / name for d in dirs if (d / name).is_file())
        # The whole file, as include_bytes! puts it: a piece of it can be in another font too.
        probe = path.read_bytes()
    if probe and probe in app:
        found.append(name)
if found:
    sys.exit(f"FAIL: {sys.argv[1]} holds {', '.join(found)}: only the parts folder should")
print("OK: no translation, part font or shaping code in the app")
