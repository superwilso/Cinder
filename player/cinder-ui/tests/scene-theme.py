#!/usr/bin/env python3
"""Writes the test themes of a scene (docs/THEME_PICTURES.md) beside this file: scene-theme/ uses
every part, scene-turned/ the same sheets on a turned page. All art is flat shapes drawn here."""

import math, os, struct, zlib

HERE = os.path.dirname(os.path.abspath(__file__))


class Art:
    def __init__(s, w, h, fill=(0, 0, 0, 0)):
        s.w, s.h = w, h
        s.px = [fill] * (w * h)

    def put(s, x, y, c):
        if 0 <= x < s.w and 0 <= y < s.h:
            s.px[y * s.w + x] = c

    def rect(s, x, y, w, h, c):
        for j in range(y, y + h):
            for i in range(x, x + w):
                s.put(i, j, c)

    def disc(s, cx, cy, r, c):
        for j in range(int(cy - r), int(cy + r) + 1):
            for i in range(int(cx - r), int(cx + r) + 1):
                if math.hypot(i + 0.5 - cx, j + 0.5 - cy) <= r:
                    s.put(i, j, c)

    def tri(s, a, b, c, col):
        def side(p, q, x, y):
            return (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0])

        for j in range(min(a[1], b[1], c[1]), max(a[1], b[1], c[1]) + 1):
            for i in range(min(a[0], b[0], c[0]), max(a[0], b[0], c[0]) + 1):
                d = [side(a, b, i, j), side(b, c, i, j), side(c, a, i, j)]
                if all(v >= 0 for v in d) or all(v <= 0 for v in d):
                    s.put(i, j, col)

    def png(s):
        def chunk(k, d):
            return struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))

        rows = b"".join(
            b"\0" + bytes(v for p in s.px[j * s.w : (j + 1) * s.w] for v in p) for j in range(s.h)
        )
        head = struct.pack(">IIBBBBB", s.w, s.h, 8, 6, 0, 0, 0)
        return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


INK, DIM = (232, 228, 216, 255), (110, 108, 100, 255)
RED, GOLD, GREEN = (214, 72, 48, 255), (222, 176, 40, 255), (40, 190, 90, 255)
SHELL, LABEL, HOLE = (44, 52, 66, 255), (196, 184, 150, 255), (16, 18, 22, 255)

# 3 x 5 letters, a row of three bits each.
FONT = dict(
    zip(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-:.()'!_+",
        [int(v, 8) for v in (
            "25755 65656 34443 65556 74647 74644 34553 55755 72227 11152 55655 44447 57755 65555 25552 "
            "65644 25563 65655 34216 72222 55557 55552 55775 55255 55222 71247 "
            "75557 26227 71747 71717 55711 74717 74757 71111 75757 75717 00700 02020 00002 12221 42224 "
            "22000 22202 00007 02720"
        ).split()],
    )
)


def glyph(a, ch, x, y, w, h, c):
    """`ch` in a w x h cell at (x, y)."""
    bits = FONT.get(ch)
    if bits is None:
        return
    s = max(1, min(w // 4, h // 6))
    for j in range(5):
        for i in range(3):
            if bits >> (3 * (4 - j) + (2 - i)) & 1:
                a.rect(x + (w - 3 * s) // 2 + i * s, y + (h - 5 * s) // 2 + j * s, s, s, c)


def back_panel():
    a = Art(480, 300, SHELL)
    a.rect(8, 8, 464, 284, (60, 70, 88, 255))
    a.rect(30, 30, 420, 200, LABEL)
    a.rect(30, 44, 420, 8, RED)
    a.rect(30, 56, 420, 8, GOLD)
    a.rect(60, 84, 360, 118, HOLE)
    a.rect(12, 240, 456, 48, HOLE)
    return a


def reel():
    a = Art(220, 220)
    a.disc(110, 110, 108, INK)
    a.disc(110, 110, 88, HOLE)
    for k in range(3):
        t = k * math.tau / 3
        for r in range(20, 100):
            a.disc(110 + r * math.cos(t), 110 + r * math.sin(t), 9, INK)
    a.disc(110, 110, 36, GOLD)
    a.disc(110, 110, 12, HOLE)
    a.disc(110 + 64, 110, 8, RED)
    return a


def film():
    a = Art(160, 60)
    for n in range(12):
        x, y = n % 4 * 40, n // 4 * 20
        a.rect(x, y, 40, 20, HOLE)
        a.rect(x + 2 + n * 3, y + 6, 4, 8, GREEN)
    return a


def marks():
    a = Art(18, 9)
    a.tri((1, 0), (8, 4), (1, 8), GREEN)
    for (x, y) in ((11, 3), (15, 3)):
        a.disc(x + 0.5, y, 2.5, RED)
    a.tri((9, 4), (17, 4), (13, 8), RED)
    return a


def keys():
    """Columns: prev, play, next, shuffle, repeat, places, time, visualiser. Rows: plain, down, on,
    on and down."""
    a = Art(8 * 78, 4 * 64)
    for row, (ground, ink) in enumerate(
        [((74, 82, 98, 255), INK), (HOLE, INK), ((74, 82, 98, 255), GOLD), (HOLE, GOLD)]
    ):
        for col in range(8):
            x, y = col * 78, row * 64
            a.rect(x + 2, y + 2, 74, 60, ground)
            a.rect(x + 2, y + 2, 74, 3, DIM if row % 2 == 0 else HOLE)
            cx, cy = x + 39, y + 32 + (2 if row % 2 else 0)
            if col == 0:
                a.rect(cx - 16, cy - 12, 5, 24, ink)
                a.tri((cx + 14, cy - 12), (cx - 8, cy), (cx + 14, cy + 12), ink)
            elif col == 1:
                a.tri((cx - 16, cy - 13), (cx + 2, cy), (cx - 16, cy + 13), ink)
                a.rect(cx + 6, cy - 12, 5, 24, ink)
                a.rect(cx + 14, cy - 12, 5, 24, ink)
            elif col == 2:
                a.tri((cx - 14, cy - 12), (cx + 8, cy), (cx - 14, cy + 12), ink)
                a.rect(cx + 11, cy - 12, 5, 24, ink)
            else:
                word = ["SHUF", "REP", "MENU", "TIME", "VIZ"][col - 3]
                for i, ch in enumerate(word):
                    glyph(a, ch, cx - len(word) * 7 + i * 14, cy - 12, 14, 24, ink)
    return a


def posbar():
    a = Art(248 + 29 + 29, 10)
    a.rect(0, 2, 248, 6, HOLE)
    for x in range(4, 244, 8):
        a.rect(x, 4, 4, 2, DIM)
    for x, c in ((248, GOLD), (277, INK)):
        a.rect(x, 0, 29, 10, c)
        a.rect(x + 13, 1, 3, 8, HOLE)
    return a


def volume():
    """28 backgrounds, 15 px apart, and under them the thumb and the held thumb."""
    a = Art(68, 28 * 15 + 12)
    for k in range(28):
        y = k * 15
        a.rect(0, y + 4, 68, 6, HOLE)
        a.rect(1, y + 5, max(1, 66 * k // 27), 4, (40 + 7 * k, 200 - 5 * k, 60, 255))
    a.rect(0, 28 * 15, 14, 11, INK)
    a.rect(14, 28 * 15, 14, 11, GOLD)
    return a


def digits():
    a = Art(12 * 9, 13)
    for i, ch in enumerate("0123456789-"):
        glyph(a, ch, i * 9, 0, 9, 13, GREEN)
    return a


def classic():
    rows = [
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ\"@",
        "0123456789\u2026.:()-'!_+\\/[]^&%,=$#",
        "   ?*",
    ]
    a = Art(31 * 5, 18)
    for j, row in enumerate(rows):
        for i, ch in enumerate(row):
            glyph(a, ch, i * 5, j * 6, 5, 6, INK)
    return a


SHEETS = dict(back=back_panel, reel=reel, film=film, marks=marks, keys=keys, bar=posbar, vol=volume,
              digits=digits, text=classic)

HEAD = """format = 2
name = %s
author = Cinder
about = Test theme: every part of a theme's own pictures
""" + "".join(f"sheet.{n} = {n}.png\n" for n in SHEETS) + """sheet.digits.cells = 9x13 digits
sheet.text.cells = 5x6 classic
"""


def button(n, x, y, col, does, on=False, w=78, h=64):
    at = col * 78
    s = f"layout.all.button.{n} = {x},{y} {w}x{h} do {does} sheet keys at {at},0 78x64 down {at},64"
    if on:
        s += f" on {at},128 on-down {at},192"
    return s + " sharp\n"


UPRIGHT = (
    HEAD % "Scene test"
    + """np.bar = hide
layout.all.page = none
layout.all.title = none
layout.all.like = none
layout.all.rail = none
layout.all.times = none
layout.all.transport = none
layout.all.toolbar = none

# the deck
layout.all.pic.1 = 0,0 480x300 sheet back sharp
layout.all.pic.2 = 62,78 130x130 disc colour #6b3a22 size 130 to 60
layout.all.pic.3 = 72,88 110x110 sheet reel at 0,0 220x220 turn 33
layout.all.pic.4 = 298,88 110x110 sheet reel turn 20 back
layout.all.pic.5 = 200,88 80x40 sheet film at 0,0 40x20 frames 12 across 4 every 55 sharp
layout.all.pic.6 = 212,136 56x56 cover circle
layout.all.pic.7 = 40,250 18x18 sheet marks at 0,0 9x9 sharp when playing
layout.all.pic.8 = 424,34 18x18 sheet marks at 9,0 9x9 sharp when liked

layout.all.letters.1 = 68,246 w110 sheet digits size 26 sharp "{played}"
layout.all.letters.2 = 196,253 w260 sheet text size 12 slide sharp "{title} - {artist}"

layout.all.viz = 24,306 432x56 colours #d64830 #deb028 #28be5a
layout.all.list = 24,368 432x170 row 34 size 18 colour #9ad8a8 now #ffffff on #24408a
layout.huge.list = 24,368 432x176 row 44 size 26 colour #9ad8a8 now #ffffff on #24408a

layout.all.slider.1 = 24,556 432x20 do seek sheet bar at 0,0 248x10 thumb 248,0 29x10 thumb-down 277,0 sharp
layout.all.slider.2 = 24,592 204x39 do volume sheet vol at 0,0 68x13 levels 28 step 15 thumb 0,420 14x11 thumb-down 14,420 sharp
layout.all.slider.3 = 252,592 204x39 do balance colour accent

"""
    + button(1, 24, 648, 0, "prev")
    + button(2, 112, 648, 1, "play-pause")
    + button(3, 200, 648, 2, "next")
    + button(4, 288, 648, 3, "shuffle", on=True)
    + button(5, 376, 648, 4, "repeat", on=True)
    + button(6, 24, 724, 5, "places")
    + button(7, 112, 724, 6, "time", on=True)
    + button(8, 200, 724, 7, "visualiser", on=True)
    + "layout.all.button.9 = 196,200 88x56 do info\n"
    + "layout.all.button.10 = 412,22 56x56 do like\n"
    + "layout.all.back = 392,728\n"
)

TURNED = (
    HEAD % "Scene turned"
    + """np.turn = left

layout.all.pic.1 = 0,0 480x300 sheet back sharp
layout.all.pic.2 = 62,78 130x130 disc colour #6b3a22 size 130 to 60
layout.all.pic.3 = 72,88 110x110 sheet reel turn 33
layout.all.pic.4 = 298,88 110x110 sheet reel turn 33
layout.all.pic.5 = 200,88 80x40 sheet film at 0,0 40x20 frames 12 across 4 sharp
layout.all.pic.6 = 212,136 56x56 cover circle

layout.all.letters.1 = 68,246 w110 sheet digits size 26 sharp "{played}"
layout.all.letters.2 = 196,253 w260 sheet text size 12 slide sharp "{title} - {artist}"

layout.all.box.1 = 492,8 300x36 fill colour panel round 6
layout.all.text.1 = 500,14 w284 size 22 align center "SIDE A: {title}"
layout.all.viz = 492,52 300x60
layout.all.list = 492,120 300x180 row 36 size 20 on #24408a
layout.all.slider.1 = 24,312 748x20 do seek sheet bar at 0,0 248x10 thumb 248,0 29x10 sharp

"""
    + button(1, 24, 396, 0, "prev")
    + button(2, 112, 396, 1, "play-pause")
    + button(3, 200, 396, 2, "next")
    + button(4, 288, 396, 3, "shuffle", on=True)
    + button(5, 376, 396, 5, "places")
    + "layout.all.button.6 = 720,400 64x56 do back\n"
)


if __name__ == "__main__":
    pics = {n: f().png() for n, f in SHEETS.items()}
    for folder, conf in (("scene-theme", UPRIGHT), ("scene-turned", TURNED)):
        d = os.path.join(HERE, folder)
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, "theme.conf"), "w") as f:
            f.write(conf)
        for n, b in pics.items():
            with open(os.path.join(d, n + ".png"), "wb") as f:
                f.write(b)
