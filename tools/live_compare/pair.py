#!/usr/bin/env python3
"""Three-up images per screen and size: v0.4 | v0.5 | live player, from names.tsv.

usage: python3 pair.py [player/out dir]
Reads <out>/*.png (v0.4, `cinder-host`), <out>/v5/cinder-*.png (`cinder-host --v5`) and
<out>/live/shots (capture.js); writes <out>/live/pairs/<screen>-<size>.png and
<out>/live/missing.txt (screens a build has no preview of).
"""
import os
import sys

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "../../player/out")
W, H, GAP, TOP = 480, 800, 16, 30


def first(*paths):
    return next((p for p in paths if p and os.path.exists(p)), None)


def main():
    rows = [line.rstrip("\n").split("\t") for line in open(os.path.join(HERE, "names.tsv"), encoding="utf-8")]
    rows = [r for r in rows if r[0] and not r[0].startswith("#")]
    pairs = os.path.join(OUT, "live", "pairs")
    os.makedirs(pairs, exist_ok=True)
    missing, made = [], 0
    for live, v5, v4, _js in rows:
        for size in ("big", "huge"):
            shots = [
                ("v0.4 " + (v4 or "-"), first(v4 and f"{OUT}/{v4}.png")),
                ("v0.5 " + (v5 or "-"), first(v5 and f"{OUT}/v5/cinder-{v5}-{size}.png", v5 and f"{OUT}/v5/cinder-{v5}.png")),
                ("live " + live, first(f"{OUT}/live/shots/{live}-{size}.png")),
            ]
            if not shots[2][1]:
                missing.append(f"{live}-{size}\tno live shot: run capture.js")
                continue
            for label, path in shots[:2]:
                if not path:
                    missing.append(f"{live}-{size}\t{label.split()[0]} has none")
            im = Image.new("RGB", (3 * W + 2 * GAP, H + TOP), (60, 60, 60))
            d = ImageDraw.Draw(im)
            for i, (label, path) in enumerate(shots):
                x = i * (W + GAP)
                d.text((x + 8, 8), label, fill=(255, 255, 255))
                if path:
                    im.paste(Image.open(path).convert("RGB").resize((W, H)), (x, TOP))
            im.save(os.path.join(pairs, f"{live}-{size}.png"))
            made += 1
    with open(os.path.join(OUT, "live", "missing.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(missing) + "\n")
    print(f"{made} three-ups in {pairs}; {len(missing)} gaps in {OUT}/live/missing.txt")


if __name__ == "__main__":
    main()
