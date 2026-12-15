#!/usr/bin/env python3
"""Cut the six `type.font` theme fonts (serif slab narrow clear round pixel) to Latin, 2-3 static weights each.

Redo:  pip install fonttools==4.46.0 ; python3 make_theme_fonts.py   (run it from anywhere; writes next to itself)
Sources: github.com/google/fonts at the commit below, folder ofl/<name>/ (all SIL OFL 1.1; the OFL.txt of each is
saved here as <Family>-OFL.txt). A subset is a Modified Version: Source Serif 4 reserves the name "Source"
(its name table says so), so that cut is renamed Cinder Serif. The rest reserve nothing and keep their names.
Nunito (round) and Pixelify Sans (pixel) are variable fonts, cut at wght 400/600/700 like Source Serif 4 (no opsz axis).
Weights land on Cinder's Weight roles: Regular (+Light), SemiBold, Bold (+ExtraBold). Atkinson has no SemiBold: Bold stands in.
"""
import io, sys, urllib.parse, urllib.request
from pathlib import Path
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

COMMIT = "99c71a05dd6b9e1224bd42d3ecef52ad91f72f65"  # google/fonts, 2026-12-15
URL = f"https://raw.githubusercontent.com/google/fonts/{COMMIT}/ofl/"
OUT = Path(__file__).resolve().parent
# Basic Latin, Latin-1, Latin Extended-A, general punctuation, and what Cinder draws: euro, TM, arrows, minus.
RANGES = [(0x20, 0x7E), (0xA0, 0xFF), (0x100, 0x17F), (0x2010, 0x2027), (0x2030, 0x203A), (0x20AC, 0x20AC),
          (0x2122, 0x2122), (0x2190, 0x2195), (0x2212, 0x2212)]
UNICODES = [c for a, b in RANGES for c in range(a, b + 1)]
# (out family, source folder, source files by weight name -> (file, wght axis value or None), new family or None)
FONTS = [
    ("SourceSerif4", "sourceserif4", {"Regular": 400, "SemiBold": 600, "Bold": 700}, "Cinder Serif"),
    ("ZillaSlab", "zillaslab", {}, None),
    ("BarlowCondensed", "barlowcondensed", {}, None),
    ("AtkinsonHyperlegible", "atkinsonhyperlegible", {}, None),
    ("Nunito", "nunito", {"Regular": 400, "SemiBold": 600, "Bold": 700}, None),
    ("PixelifySans", "pixelifysans", {"Regular": 400, "SemiBold": 600, "Bold": 700}, None),
]
STATIC = {"zillaslab": "ZillaSlab-%s.ttf", "barlowcondensed": "BarlowCondensed-%s.ttf",
          "atkinsonhyperlegible": "AtkinsonHyperlegible-%s.ttf"}
VARIABLE = {"sourceserif4": "SourceSerif4[opsz,wght].ttf", "nunito": "Nunito[wght].ttf",
            "pixelifysans": "PixelifySans[wght].ttf"}


def get(folder, name):
    return urllib.request.urlopen(URL + folder + "/" + urllib.parse.quote(name)).read()


def cut(data, wght, rename, weight_name):
    font = TTFont(io.BytesIO(data))
    if "fvar" in font:
        axes = {"wght": wght, "opsz": 20} if "opsz" in [a.axisTag for a in font["fvar"].axes] else {"wght": wght}
        font = instancer.instantiateVariableFont(font, axes)
    o = subset.Options(); o.hinting = False; o.layout_features = []; o.notdef_outline = True
    o.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    s = subset.Subsetter(options=o); s.populate(unicodes=UNICODES); s.subset(font)
    if rename:
        fam = rename
        full = fam + ("" if weight_name == "Regular" else " " + weight_name)
        ps = fam.replace(" ", "") + "-" + weight_name
        for r in font["name"].names:
            v = {1: full, 2: "Bold" if weight_name == "Bold" else "Regular", 3: ps, 4: full, 6: ps}.get(r.nameID)
            if v:
                r.string = v.encode(r.getEncoding()) if r.platformID == 1 else v
    return font


def main():
    for fam, folder, weights, rename in FONTS:
        out = (rename or fam).replace(" ", "")
        note = b"Cinder Serif is a Modified Version (a Latin subset) of Source Serif 4, renamed because the original\nreserves the name \"Source\". Copyright and licence of the original follow.\n\n" if rename else b""
        (OUT / (out + "-OFL.txt")).write_bytes(note + get(folder, "OFL.txt"))
        if folder in VARIABLE:
            src = get(folder, VARIABLE[folder]); jobs = [(n, src, w) for n, w in weights.items()]
        else:
            want = ["Regular", "Bold"] if folder == "atkinsonhyperlegible" else ["Regular", "SemiBold", "Bold"]
            jobs = [(n, get(folder, STATIC[folder] % n), None) for n in want]
        for n, data, w in jobs:
            f = cut(data, w, rename, n)
            dest = OUT / (out + "-" + n + ".ttf")
            f.save(dest)
            print(dest.name, dest.stat().st_size)


if __name__ == "__main__":
    sys.exit(main())
