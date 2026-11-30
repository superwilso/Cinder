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
    elif cur and line.startswith("| ") and not line.startswith("| v0.4") and not line.startswith("|---"):
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) == 4:
            cur[1].append(cells)

def kind(d):
    k = d.split(":")[0].split(" ")[0].split(",")[0].lower()
    return k if k in ("keep", "merge", "cut", "advanced") else "keep"

def md(s):
    s = html.escape(s, quote=False)
    return re.sub(r"`([^`]+)`", r"\1", s)

TAG = {
    "keep": "color: var(--dim); border: 1px solid var(--line)",
    "merge": "color: var(--acc); border: 1px solid var(--acc)",
    "advanced": "color: var(--ink); border: 1px solid var(--ctrl)",
    "cut": "color: var(--acc-ink); background: var(--acc); border: 1px solid var(--acc)",
}
rows_all = [r for _, rs in groups for r in rs]
count = {k: sum(kind(r[3]) == k for r in rows_all) for k in TAG}
cuts = [r for r in rows_all if kind(r[3]) == "cut"]
merges = [r for r in rows_all if kind(r[3]) == "merge"]

def est(text, width_px, px=17):
    return max(1, -(-len(text) * px * 0.5 // width_px))

out, h = [], 0
def row(r):
    global h
    k = kind(r[3])
    lines = max(est(r[0], 400), est(r[1], 420), est(r[3], 300))
    h += 22 + 25 * lines
    return (f'<div class="r"><div class="a">{md(r[0])}</div><div class="b">{md(r[1])}</div>'
            f'<div class="p mono">{md(r[2])}</div><div class="d"><span class="tag mono" style="{TAG[k]}">'
            f'{k.upper()}</span><span class="dt">{md(r[3].split(":",1)[1].strip() if ":" in r[3] else r[3][len(k):].strip(" ,;"))}</span></div></div>')

head = ('<div class="r hd mono"><div>V0.4</div><div>V0.5 HOME</div><div>PHASE</div><div>DECISION</div></div>')
body = []
h = 300
body.append('<div class="sec">Decide these first</div>'); h += 70
body.append(head); h += 40
for r in cuts + merges: body.append(row(r))
for name, rs in groups:
    body.append(f'<div class="sec">{md(name)}</div>'); h += 70
    body.append(head); h += 40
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
.r{{display:grid;grid-template-columns:400px 420px 64px minmax(0,1fr);column-gap:24px;padding:11px 0;border-top:1px solid var(--line);font-size:17px;line-height:25px}}
.hd{{font-size:12px;letter-spacing:.14em;color:var(--faint);border-top:none;padding:0 0 8px}}
.a{{color:var(--ink)}} .b{{color:var(--ink)}} .p{{font-size:14px;color:var(--dim)}}
.d{{color:var(--dim)}}
.tag{{display:inline-block;font-size:11px;letter-spacing:.1em;padding:1px 6px;margin-right:10px;vertical-align:2px}}
.sec{{font-size:30px;font-weight:800;letter-spacing:-0.01em;margin:44px 0 14px}}
</style>
</helmet>
<div style="width: 1280px; box-sizing: border-box; padding: 48px 56px 64px; background: var(--bg); color: var(--ink); font-family: 'Hanken Grotesk', sans-serif">
  <div style="font-size: 44px; font-weight: 800; letter-spacing: -0.01em">Every v0.4 feature, and where it lives in v0.5</div>
  <div style="font-size: 19px; line-height: 28px; color: var(--dim); margin-top: 10px; max-width: 980px">All 58 v0.4 screens, every Settings, Sound, Bluetooth and Wi-Fi row, the gestures and the opt-ins. {summary}. Nothing is removed until you agree: edit a decision here or leave a comment on it. Opt-ins stay opt-ins.</div>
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
