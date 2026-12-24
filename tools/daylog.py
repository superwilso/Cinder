#!/usr/bin/env python3
"""daylog.py: what went wrong on the player today, after a day of normal use.

    python3 tools/daylog.py DIR              copy the logs off the player into DIR (new), then report
    python3 tools/daylog.py DIR --at 14:20   the log two minutes either side of that time
    python3 tools/daylog.py DIR --no-pull    report on logs already copied
    python3 tools/daylog.py --selftest

The player keeps two logs, this start and the one before, so run it every evening. Read-only on the
player. Times of day come from the log's `clock:` lines (cinder-home/src/wall_clock_log.h); a build
without them shows the log's own seconds.
"""
import argparse, bisect, datetime, pathlib, re, subprocess, sys

FILES = {"cinderhome.log.1": "/contents/cinderhome.log.1", "cinderhome.log": "/contents/cinderhome.log",
         "cinder_mono.log": "/tmp/cinder_mono.log", "scrobbler.log": "/contents/.scrobbler.log"}
LINE = re.compile(r"^\[[\w-]+\]\s+(\d+\.\d+) (.*)")
STALL = re.compile(r"stall: loop pass (\d+) ms")
FREEZE_MS = 200
# The three lines the "Speed" part reads, and what each is held against (docs/AUDIT_2026-12-22.md).
FIRST_FRAME = "render_driver: first frame painted"
LIBRARY = re.compile(r"cinder-ffi: build_library (\d+) ms")
# `stall: loop pass N ms`, `stall: call 'x' N ms`, `stall: housekeeping N ms`; the visualiser's gives
# three parts instead of a total.
ANY_STALL = re.compile(r"stall: (?!viz ).*?(\d+) ms")
VIZ_STALL = re.compile(r"stall: viz \w+ poll=(\d+) stop=(\d+) start=(\d+) ms")
BOOT_S = 15          # bring-up is slow by design; its stalls are not a freeze anyone sees
# What each heading looks for. Lines that only mention a word ("default", "timeout -> panel off") must not match.
PROBLEMS = [
    ("Crashes", re.compile(r"FATAL|fault thread|crash_streak|AUDIO STOPPED|soft restart")),
    ("Sound errors", re.compile(r"frames failed: -|xrun|underrun", re.I)),
    ("Bluetooth", re.compile(r"\bbt[\w-]*: .*(failed|threw|unavailable|gave nothing|refused|did NOT)|redial gave up")),
    ("Wi-Fi", re.compile(r"wifi: .*(rc=-?[1-9]|failed|refused)")),
    ("Sleep", re.compile(r"suspend: .*(write failed|refused)")),
]


class Log:
    """One start of the app: its lines with their seconds, and the times of day it names."""

    def __init__(self, text):
        self.lines, at = [], 0.0
        for raw in text.splitlines():
            m = LINE.match(raw)
            if m:
                at = float(m[1])
            self.lines.append((at, m[2] if m else raw))
        self.clock = []
        for s, t in self.lines:
            if re.match(r"clock: \d{4}-", t):   # not "clock: set …", a change of the clock or zone
                self.clock.append((s, datetime.datetime.strptime(t[7:26], "%Y-%m-%d %H:%M:%S")))

    def when(self, s):
        """The time of day at second `s`, or the second itself when the log never says."""
        if not self.clock:
            return f"{s:.0f} s"
        i = max(0, bisect.bisect_right([c[0] for c in self.clock], s) - 1)
        base, wall = self.clock[i]
        return (wall + datetime.timedelta(seconds=s - base)).strftime("%H:%M:%S")

    def freezes(self):
        """(seconds, ms, what the app was told just before) of each long pass, worst first."""
        out, last = [], ""
        for s, t in self.lines:
            m = STALL.search(t)
            if m and int(m[1]) > FREEZE_MS and s > BOOT_S:
                out.append((s, int(m[1]), last))
            elif re.match(r"(carry_out|transport|touch|bt|wifi|screen|viz)\b.*:", t):
                last = t
        return sorted(out, key=lambda f: -f[1])

    def problems(self):
        return {name: [(s, t) for s, t in self.lines if pat.search(t)] for name, pat in PROBLEMS}


# Keep the input queue separate from time spent in the app. The evdev timestamp
# is the earliest observation we have. Neither timestamp measures audible sound.
def rocker(log):
    presses = {}
    for s, line in log.lines:
        m = re.fullmatch(r"rocker: (\d+) (down|repeat|up|want|write) (.*)", line)
        if not m or m[1] == "0":
            continue
        n, event = m[1], m[2]
        fields = dict(re.findall(r"(\w+)=([^ ]+)", m[3]))
        now = round(s * 1000)
        if event == "down":
            if fields.get("bt") != "0" or fields.get("locked") != "0":
                continue
            presses[n] = dict(start=now, fields=fields, want=[], writes=[], errors=0, repeats=0)
        elif n in presses:
            p = presses[n]
            if event == "up":
                p["release"] = now
                age = fields.get("age", "")
                if age.isdecimal():
                    p["release"] -= int(age)
            elif event == "write":
                if fields.get("ok") == "1":
                    p["writes"].append(now)
                else:
                    p["errors"] += 1
            elif event == "want":
                p["want"].append(now)
            elif event == "repeat":
                p["repeats"] += 1
    return presses.values()


def rocker_report(log):
    for p in rocker(log):
        start, fields = p["start"], p["fields"]
        age = fields.get("age", "")
        known = age.isdecimal()
        first = p["writes"][0] - start if p["writes"] else None
        tail = p["writes"][-1] - p["release"] if p["writes"] and "release" in p else None
        desc = [log.when(start / 1000), "vol" + fields.get("key", "?")]
        desc.extend(f"{k}={fields.get(k, '?')}" for k in ("hold", "lit", "early"))
        desc.append(f"input={age}ms" if known else "input=?")
        if p["want"]:
            desc.append(f"request={p['want'][0] - start}ms")
        if first is not None:
            desc.append(f"app-to-write={first}ms")
            # Flag anything over one jack coalescing interval (sound_chain.h).
            if first + (int(age) if known else 0) > 150:
                desc.append("DELAYED")
        else:
            desc.append("no write observed")
        desc.append(f"requests={len(p['want'])} writes={len(p['writes'])} kernel-repeats={p['repeats']}")
        if p["errors"]:
            desc.append(f"failed={p['errors']}")
        if "release" not in p:
            desc.append("no release observed")
        elif tail is not None and tail > 0:
            desc.append(f"after-release={tail}ms")
        yield " ".join(desc)


# How long each Bluetooth link took, from the first ask (a row tapped, or the reconnect ladder seeing the
# link down) to the rocker moving over to the headphones. The buds took ~55 s on 12-15 (DEVICE_CHECKLIST 68.5).
ASK = re.compile(r"bt-paired: row \d+: RequestConnection|bt-reconnect: link is down")


def bt_links(log):
    """(asked, up, what asked, waits) per link: waits counts AvSrc's 30 s 'connecting' with no link."""
    asked = what = None
    waits = 0
    for s, t in log.lines:
        if ASK.search(t) and asked is None:
            asked, what, waits = s, t.split(":")[0] + (" row tap" if "row" in t else ""), 0
        elif "AvSrc has said 'connecting'" in t:
            waits += 1
        elif "rocker now drives BLUETOOTH" in t:
            yield (asked if asked is not None else s), s, what or "already asked", waits
            asked = None
        elif "rocker now drives the 3.5 mm jack" in t:
            asked = None


def speed(log):
    """The "Speed" lines; none for what the log does not have."""
    first = next((s for s, t in log.lines if t.startswith(FIRST_FRAME)), None)
    if first is not None:
        yield f"first frame {first * 1000:.0f} ms after start (12-22: 573 ms)"
    built = next((m[1] for _, t in log.lines if (m := LIBRARY.search(t))), None)
    if built:
        yield f"library built in {built} ms (12-22: 1358 ms)"
    stalls = []
    for s, t in log.lines:
        if m := VIZ_STALL.search(t) or ANY_STALL.search(t):
            stalls.append((sum(map(int, m.groups())), s, t))
    if stalls:
        yield "longest stalls (mark: pages no pause over 100 ms; play, skip, pause, seek 200 ms)"
        for ms, s, t in sorted(stalls, key=lambda k: -k[0])[:5]:
            yield f"  {log.when(s)}  {ms} ms  {t[:90]}"


def report(name, log):
    end = log.lines[-1][0] if log.lines else 0
    print(f"\n{name}: {log.when(0)} to {log.when(end)}, {end / 3600:.1f} h awake")
    lines = list(speed(log))
    if lines:
        print("  Speed (marks and 12-22 figures: docs/AUDIT_2026-12-22.md)")
        for line in lines:
            print("   ", line)
    fr = log.freezes()
    print(f"  Freezes over {FREEZE_MS} ms: {len(fr)}")
    for s, ms, last in fr[:5]:
        print(f"    {log.when(s)}  {ms} ms  after: {last[:90] or '-'}")
    for row in rocker_report(log):
        print("  ", row)
    links = sorted(bt_links(log), key=lambda k: k[0] - k[1])
    if links:
        print(f"  Bluetooth links: {len(links)}, slowest first")
        for asked, up, what, waits in links[:5]:
            stuck = f", {waits}x 30 s 'connecting'" if waits else ""
            print(f"    {log.when(up)}  up {up - asked:.1f} s after {what}{stuck}")
    for what, hits in log.problems().items():
        print(f"  {what}: {len(hits)}")
        for s, t in hits[:5]:
            print(f"    {log.when(s)}  {t[:120]}")


def around(log, hhmm):
    """The lines two minutes either side of a time of day; none when the log does not cover it."""
    if not log.clock:
        return []
    h, m = map(int, hhmm.split(":"))
    want = h * 60 + m
    out = []
    for s, t in log.lines:
        c = log.when(s)
        off = abs(int(c[:2]) * 60 + int(c[3:5]) - want)
        if min(off, 1440 - off) <= 2:
            out.append(f"{c}  {t}")
    return out


def pull(d):
    d.mkdir(parents=True)   # an existing folder is an earlier day's: refuse rather than mix them
    for name, path in FILES.items():
        r = subprocess.run(["adb", "pull", path, str(d / name)], capture_output=True, text=True, timeout=60)
        if r.returncode:
            print(f"not copied: {path}", file=sys.stderr)


def selftest():
    # Lines as the player wrote them (12-16 to 12-20), with clock lines added.
    t = Log("""[cinder-home]    3.156 stall: loop pass 309 ms
[cinder-home]    4.617 volume: using built-in default (amixer card0 'master volume' 0..120)
[cinder-home]   20.000 clock: 2026-12-20 14:00:00
[cinder-home]   45.467 carry_out: next
[cinder-audio] next took 95 ms
[cinder-home]   45.900 stall: loop pass 458 ms
[cinder-home]   46.000 stall: loop pass 62 ms
[cinder-home]  100.978 screen: idle timeout -> panel off (touch or Power wakes it)
[cinder-home]  101.000 mono-shim: 108.1 [348] jack: pcm 0xb6e0 write of 960 frames failed: -32
[cinder-home]  110.000 clock: 2026-12-20 15:30:00
[cinder-home]  110.500 clock: set 1798111705 -> rc=0 (system clock + RTC set)
[cinder-home]  111.000 wifi: act 63 -> rc=0
[cinder-home]  112.000 wifi: act 64 -> rc=-110
[cinder-home]  113.000 wifi: listenbrainz -> 27 Sent 27 songs""")
    assert [(f[1], f[2]) for f in t.freezes()] == [(458, "carry_out: next")], t.freezes()
    p = {k: len(v) for k, v in t.problems().items()}
    assert p == {"Crashes": 0, "Sound errors": 1, "Bluetooth": 0, "Wi-Fi": 1, "Sleep": 0}, p
    assert t.when(45.9) == "14:00:25" and t.when(111) == "15:30:01"     # it slept in between
    assert len(around(t, "15:31")) == 5 and not around(t, "18:00")
    assert Log("[cinder-home] 5.0 main: start").when(5) == "5 s"
    v = Log("""[cinder-home] 1.000 rocker: 1 down key=- age=90 hold=1 lit=0 early=1 locked=0 bt=0
[cinder-home] 1.009 rocker: 1 want level=30 queued=1
[cinder-home] 1.080 rocker: 1 write level=30 cost=2 via=ioctl ok=1
[cinder-home] 1.250 rocker: 1 repeat key=- age=1
[cinder-home] 1.252 rocker: 1 want level=29 queued=0
[cinder-home] 1.260 hold: switch on
[cinder-home] 1.270 rocker: 1 up key=- age=30
[cinder-home] 1.275 rocker: 2 down key=+ age=-1 hold=1 lit=0 early=1 locked=1 bt=0
[cinder-home] 1.280 rocker: 1 write level=29 cost=28 via=ioctl ok=1
[cinder-home] 1.290 rocker: 3 down key=+ age=0 hold=0 lit=1 early=0 locked=0 bt=1
[cinder-home] 1.300 rocker: 4 down key=+ age=-1 hold=0 lit=1 early=0 locked=0 bt=0
[cinder-home] 1.310 rocker: 4 write level=30 cost=8 via=amixer ok=0""")
    first, last = rocker_report(v)
    assert "app-to-write=80ms DELAYED" in first and "after-release=40ms" in first
    assert "request=9ms" in first and "requests=2 writes=2" in first
    assert "input=?" in last and "failed=1" in last and "no release observed" in last
    assert not list(rocker_report(t))
    # From the player's log of 11-02: a row tap while the ladder ran, then a drop and the ladder again.
    b = Log("""[cinder-home] 1156.697 bt-reconnect: link is down — connectable, first attempt in 10s
[cinder-home] 1158.400 bt-paired: row 0: RequestConnection rc=1 (accepted)
[cinder-home] 1158.719 bt-reconnect: link is down — connectable, first attempt in 10s
[cinder-home] 1162.660 bt-vol: rocker now drives BLUETOOTH (GetBtStatus=3, peer named)
[cinder-home] 1162.690 bt-reconnect: link is up again — ladder disarmed
[cinder-home] 2582.207 bt-vol: rocker now drives the 3.5 mm jack (GetBtStatus=3, peer gone)
[cinder-home] 2583.068 bt-reconnect: link is down — connectable, first attempt in 10s
[cinder-home] 2595.042 bt-reconnect: RequestLastDeviceConnection rc=1 — next retry in 20s
[cinder-home] 2620.000 bt-reconnect: AvSrc has said 'connecting' for 30 s without a link — asking anyway
[cinder-home] 2640.419 bt-vol: rocker now drives BLUETOOTH (GetBtStatus=3, peer named)""")
    (a1, u1, w1, n1), (a2, u2, w2, n2) = bt_links(b)
    assert (a1, u1, w1, n1) == (1156.697, 1162.66, "bt-reconnect", 0)
    assert (a2, w2, n2) == (2583.068, "bt-reconnect", 1) and round(u2 - a2) == 57
    assert not list(bt_links(t))
    # Shaped by the format strings: cinder-home/src/main.cpp (clog_, first frame, housekeeping),
    # slow_call.h (call, loop pass), viz_analyzer.h (viz), player/cinder-core/src/library.rs
    # (build_library, an eprintln with no time of its own).
    f = Log("""[cinder-home]    0.573 render_driver: first frame painted (our own loop)
cinder-ffi: build_library 1358 ms = sql 900 (years 2, tracks 800, album_order 50, albums 48) + model 458 (grouping 200)
[cinder-home]    2.000 clock: 2026-12-22 09:00:00
[cinder-home]    3.000 stall: call 'paint' 87 ms
[cinder-home]    4.000 stall: loop pass 309 ms (worst 300 ms, ending at main.cpp:3309, cpu 20+5 ms)
[cinder-home]    5.000 stall: housekeeping 746 ms (worst 700 ms, ending at main.cpp:4288)
[cinder-home]    6.000 stall: viz stop poll=1 stop=120 start=0 ms busy=1
[cinder-home]    7.000 stall: call 'present' 55 ms
[cinder-home]    8.000 stall: loop pass 62 ms (worst 60 ms, ending at main.cpp:3320, cpu 1+0 ms)""")
    out = list(speed(f))
    assert out[0].startswith("first frame 573 ms") and out[1].startswith("library built in 1358 ms")
    assert [line.split()[:2] for line in out[3:]] == [
        ["09:00:03", "746"], ["09:00:02", "309"], ["09:00:04", "121"], ["09:00:01", "87"],
        ["09:00:06", "62"]], out
    assert not list(speed(Log("[cinder-home] 5.0 main: start")))
    print("daylog: ok")


def main():
    ap = argparse.ArgumentParser(usage=__doc__)
    ap.add_argument("dir", nargs="?", type=pathlib.Path)
    ap.add_argument("--at")
    ap.add_argument("--no-pull", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    a = ap.parse_args()
    if a.selftest:
        return selftest()
    if not a.dir:
        ap.error("which folder?")
    if a.at and not re.fullmatch(r"\d{1,2}:\d{2}", a.at):
        ap.error("--at wants a time like 14:20")
    if not (a.no_pull or a.at):
        pull(a.dir)
    for name in ("cinderhome.log.1", "cinderhome.log"):
        f = a.dir / name
        if not f.exists():
            continue
        log = Log(f.read_text(errors="replace"))
        if a.at:
            print("\n".join(around(log, a.at)) or f"{name}: nothing at {a.at}")
        else:
            report(name, log)


if __name__ == "__main__":
    main()
