#!/usr/bin/env python3
"""Draw docs/PLAN_v0.5.md's "Feature map" section as a canvas board (.dc.html).

usage: tools/featuremap_board.py OUT.dc.html
The plan is the source; rerun this after editing it, then publish the board.
"""
import html, re, sys, pathlib

plan = (pathlib.Path(__file__).resolve().parent.parent / "docs/PLAN_v0.5.md").read_text()
sec = plan.split("## Feature map", 1)[1].split("\n## ", 1)[0]

groups, cur = [], None
for line in sec.splitlines():
    if line.startswith("### "):
        cur = (line[4:].strip(), []); groups.append(cur)
    elif cur and line.startswith("| ") and not line.startswith(("| v0.4 |", "| # |")):
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) not in (3, 5):
            raise ValueError(f"Unexpected feature map row: {line}")
        cur[1].append(cells)

def kind(d):
    return re.split(r"\W", d, 1)[0].lower()

def md(s):
    s = html.escape(s, quote=False)
    return re.sub(r"`([^`]+)`", r"\1", s)

TAG = {
    "keep": "color: var(--dim); border: 1px solid var(--line)",
    "merge": "color: var(--acc); border: 1px solid var(--acc)",
    "advanced": "color: var(--ink); border: 1px solid var(--ctrl)",
    "cut": "color: var(--acc-ink); background: var(--acc); border: 1px solid var(--acc)",
}
rows_all = [r for _, rs in groups for r in rs if len(r) == 5]
if not rows_all:
    raise ValueError("No decisions found in the feature map")
count = {k: sum(kind(r[-1]) == k for r in rows_all) for k in TAG}
cuts = [r for r in rows_all if kind(r[-1]) == "cut"]
merges = [r for r in rows_all if kind(r[-1]) == "merge"]

def est(text, width_px, px=17):
    return max(1, -(-len(text) * px * 0.5 // width_px))

widths = {5: [204, 246, 174, 245, 235], 3: [64, 480, 592]}

def row(r):
    global h
    n = len(r)
    h += 24 + 25 * max(est(cell, w - 25) for cell, w in zip(r, widths[n]))
    cells = [md(cell) for cell in r]
    if n == 5:
        k = kind(r[-1])
        note = r[-1][len(k):].lstrip(" ,;:")
        cells[-1] = f'<span class="tag mono" style="{TAG[k]}">{k.upper()}</span>{md(note)}'
    return f'<div class="r r{n}">' + "".join(f'<div>{cell}</div>' for cell in cells) + '</div>'

head = '<div class="r r5 hd mono"><div>V0.4</div><div>V0.5 HOME</div><div>LIVE PLAYER</div><div>V0.5 BUILT</div><div>DECISION</div></div>'
design = '<div class="r r3 hd mono"><div>#</div><div>LIVE PLAYER</div><div>V0.5 BUILT</div></div>'
grid = "".join(f".r{n}{{grid-template-columns:{' '.join(f'{w}px' for w in ws)}}}" for n, ws in widths.items())
body = []
h = 300
body.append('<div class="sec">Cuts and merges</div>'); h += 70
body.append(head); h += 40
for r in cuts + merges: body.append(row(r))
for name, rs in groups:
    if not rs:
        continue
    body.append(f'<div class="sec">{md(name)}</div>'); h += 70
    body.append(head if len(rs[0]) == 5 else design); h += 40
    for r in rs: body.append(row(r))
h = int(h + 80)

summary = " · ".join(f"{count[k]} {k}" for k in ("keep", "merge", "advanced", "cut"))
doc = f'''<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>v0.5 feature map</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
<link href="https://fonts.googleapis.com/css2?family=Hanken+Grotesk:wght@400;600;700;800&amp;family=JetBrains+Mono:wght@300;400;700&amp;display=swap" rel="stylesheet">
<style>
body{{margin:0}}
:root{{--bg:#0d0c0b;--panel:#13110f;--line:#221f1b;--ctrl:#47433e;--ink:#ece7df;--dim:#95908a;--faint:#807b74;--acc:#f4651f;--acc-ink:#1a0a02}}
.mono{{font-family:"JetBrains Mono",monospace}}
{grid}
.r{{display:grid;column-gap:16px;padding:11px 0;border-top:1px solid var(--line);font-size:17px;line-height:25px;overflow-wrap:anywhere}}
.hd{{font-size:12px;letter-spacing:.14em;color:var(--faint);border-top:none;padding:0 0 8px}}
.r:not(.hd)>div:last-child{{color:var(--dim)}}
.tag{{display:inline-block;font-size:11px;letter-spacing:.1em;padding:1px 6px;margin-right:10px;vertical-align:2px}}
.sec{{font-size:30px;font-weight:800;letter-spacing:-0.01em;margin:44px 0 14px}}
</style>
</helmet>
<div style="width: 1280px; box-sizing: border-box; padding: 48px 56px 64px; background: var(--bg); color: var(--ink); font-family: 'Hanken Grotesk', sans-serif">
  <div style="font-size: 44px; font-weight: 800; letter-spacing: -0.01em">Every v0.4 feature, and where it lives in v0.5</div>
  <div style="font-size: 19px; line-height: 28px; color: var(--dim); margin-top: 10px; max-width: 980px">{len(rows_all)} decisions across the screens, gestures and opt-ins. {summary}. New designs and proposals follow the existing features.</div>
  {"".join(body)}
</div>
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{{"$preview":{{"width":1280,"height":{h}}}}}'>
class Component extends DCLogic {{
  renderVals() {{ return {{}}; }}
}}
</script>
</body>
</html>
'''
pathlib.Path(sys.argv[1]).write_text(doc)
print(f"{len(rows_all)} rows, {summary}, height {h}")
