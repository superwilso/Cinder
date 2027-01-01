#!/usr/bin/env python3
"""Generate recording stubs for every C entry point main.cpp calls.

main.cpp is the unit under test in this harness; everything it calls is replaced by a stub that
RECORDS the call and returns a scriptable value. That is what makes the defect class this project
keeps hitting visible off-device: "was refresh_bt_paired called during boot", "how many times a
second is this called", "is SetSelectUsingEq ever called at all" are all questions about the call
TRACE, not about a return value.

Signatures come from the real headers, so a stub cannot drift from the thing it replaces — if a
header changes, this regenerates and the harness stops compiling until it is dealt with.
"""
import re, sys, pathlib

HEADERS = [
    "player/cinder-ffi/include/cinder.h",
    "cinder-audio/include/cinder_audio.h",
    "cinder-audio/include/cinder_effects.h",
    "cinder-audio/include/cinder_analyzer.h",
    "cinder-audio/include/cinder_power.h",
    "cinder-audio/include/cinder_storage.h",
    "cinder-audio/include/cinder_codec.h",
    "cinder-audio/include/cinder_tuner.h",
]

# `TYPE name(args);` on one line — that is how every one of these headers is written. The type
# alternatives are spelled out longest-first (and `unsigned` on its own is one of them) because the
# earlier shorter pattern silently skipped `unsigned cinder_audio_listener_events(void);` and four
# `int cinder_fm_*(void);` lines that carry a trailing /* comment */ — a missed declaration is not a
# generator warning, it is a link error in the harness, which is how those five were found.
DECL = re.compile(r'^\s*((?:const\s+)?'
                  r'(?:unsigned\s+long\s+long|unsigned\s+long|unsigned\s+int|unsigned\s+char'
                  r'|signed\s+char|unsigned|long\s+long|long|int|void|float|double|char|size_t)'
                  r'(?:\s*\*+)?)\s*\b([a-z_][a-z0-9_]*)\s*\(([^;]*)\)\s*;')

ZERO = {'void': None, 'float': '0.0f', 'double': '0.0'}

# Calls whose "nothing to do" answer is not 0. `cinder_cue_skip` returns the ms to seek to, so a 0
# from a stub read as "seek to the start" and turned every scripted Next and Prev into a rewind.
DEFAULT_RETURN = {'cinder_cue_skip': '-1', 'cinder_hold_seek_end': '-1'}

# Hand-written in harness.cpp instead of generated. A generated stub returns a scripted int and
# does nothing else, which is exactly wrong for a call whose ANSWER is in its out-parameters:
# `cinder_audio_position(&cur, &tot)` left both at the caller's -1, so `tot > 0` was false and the
# whole end-of-queue half of poll_now_playing — repeat-all, the transport glyph after a queue runs
# out — was unreachable from any scenario. The fake serves a scriptable (position, duration) pair.
HAND_WRITTEN = {'cinder_audio_position', 'cinder_get_ambient', 'cinder_audio_current_uri',
                'cinder_audio_play_tracks', 'cinder_audio_edit_sequence',
                'cinder_audio_seek_ms', 'cinder_set_now_playing_uri', 'cinder_pending_play_uri',
                'cinder_zappin_confirm_handoff',
                'cinder_zappin_candidate', 'cinder_zappin_set_progress'}

def default_return(rt):
    rt = rt.strip()
    if rt == 'void':
        return None
    if '*' in rt:
        return 'nullptr'
    if rt in ('float', 'double'):
        return ZERO[rt]
    return '0'

def hand_over(root, decls):
    """--async: the player calls go through player_worker.h as they do in player_shim.cpp, which is
    read for which call is handed over (and as what kind) and which waits. Linked with --wrap, so
    the recording stubs, generated or hand-written, run behind it unchanged."""
    shim = (root / 'cinder-audio/src/player_shim.cpp').read_text()
    public = re.finditer(r'^(?:int|void) (cinder_audio_\w+)\([^)]*\)\s*\{(?:[^\n]*\}[ \t]*$|.*?^\})',
                         shim, re.M | re.S)
    sigs = {n: (rt, a) for rt, n, a in decls}
    out, names = ['#include <string>', '#include <vector>', '#include "player_worker.h"', 'extern "C" {'], []
    for m in public:
        name = m.group(1)
        k = re.search(r'worker::(?:via\(worker::(k\w+)|direct\()', m.group(0))
        if not k:
            continue
        rt, args = sigs[name]
        kind = k.group(1)
        params = [] if args in ('', 'void') else [p.strip() for p in args.split(',')]
        vals = ', '.join(re.search(r'\w+$', p).group() for p in params)
        out.append(f'{rt} __real_{name}({args or "void"});')
        out.append(f'{rt} __wrap_{name}({args or "void"}) {{')
        real = f'__real_{name}({vals})'
        mark = f'if (worker::here()) {{ cinder_harness_record("player_thread:{name}", 0); }} '
        body = f'{mark}{real}; return 0;' if rt == 'void' else f'{mark}return {real};'
        ret = '' if rt == 'void' else 'return '
        if kind == 'kStart':   # the caller's list may be gone by then, as in the shim
            out.append(f'    if (!uris || count <= 0) return {real};')
            out.append(f'    for (int i = 0; i < count; ++i) if (!uris[i]) return {real};')
            out.append('    const std::vector<std::string> list(uris, uris + count);')
            out.append('    return worker::via(worker::kStart, [list, count, start] {')
            out.append('        std::vector<const char*> p;')
            out.append('        for (const std::string& u : list) p.push_back(u.c_str());')
            out.append('        const char* const* uris = p.data();')
            out.append(f'        {body}')
            out.append('    });')
        elif kind:
            out.append(f'    {ret}worker::via(worker::{kind}, [=] {{ {body} }});')
        else:
            out.append(f'    {ret}worker::direct([=] {{ {body} }});')
        out.append('}')
        names.append(name)
    if not names:
        sys.exit('gen_stubs: found no worker:: calls in player_shim.cpp')
    return out + ['} // extern "C"'], names

def root_rel(h):
    # stubs.cpp lives in cinder-home/harness/; the headers are named relative to the repo root.
    return '../../' + h


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    # --no-ffi=LIB: the real-FFI harness links cinder-ffi itself (the header is still included).
    no_ffi = next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--no-ffi=')), None)
    root = pathlib.Path(args[0] if args else '.')
    # --no-ffi=LIB: only what that library really defines gets no stub. cinder.h also declares a few
    # the C++ shims define (cinder_volume_avls_threshold is cinder-audio's), which still need one.
    rust = set()
    if no_ffi:
        import subprocess
        nm = subprocess.run(['nm', '--defined-only', '-g', no_ffi], capture_output=True, text=True)
        rust = set(re.findall(r' T (cinder_[a-z0-9_]+)$', nm.stdout, re.M))
    decls = []
    seen = set()
    for h in HEADERS:
        p = root / h
        if not p.exists():
            continue
        for line in p.read_text().split('\n'):
            m = DECL.match(line)
            if not m:
                continue
            rt, name, args = m.group(1).strip(), m.group(2), m.group(3).strip()
            # With a real library the hand-written cinder.h fakes are compiled out (harness.cpp), so
            # one it does not define yet (cinder-app5, growing) gets a plain stub like the rest.
            if (not name.startswith('cinder_') or name in seen or name in rust
                    or (name in HAND_WRITTEN and not (no_ffi and h == HEADERS[0]))):
                continue
            seen.add(name)
            decls.append((rt, name, args))

    # Setter/getter PAIRS get wired to the harness's fake UI state store rather than being
    # independently amnesiac. cinder-ffi remembers what it was set to; a stub that does not makes
    # the app look broken in a specific and misleading way — the boot reconcile reads the BT switch
    # back as OFF after setting it ON, flips it every poll, and re-reads the radio's pairing table
    # each time. That looked exactly like a battery defect until the fake was the thing at fault.
    names = {n for _, n, _ in decls}
    stateful = set()
    for rt, name, args in decls:
        if not name.startswith('cinder_set_') or rt.strip() != 'void' and '*' in rt:
            continue
        key = name[len('cinder_set_'):]
        getter = 'cinder_get_' + key
        if getter not in names:
            continue
        # One int-ish argument, and a getter that takes none: anything else is not a plain property.
        if len([a for a in args.split(',') if a.strip()]) != 1:
            continue
        if not re.match(r'^\s*(?:const\s+)?(?:unsigned\s+|signed\s+)?(?:int|long long|long|char)\s+'
                        r'[a-z_][a-z0-9_]*\s*$', args):
            continue
        g_args = next(a for r, n, a in decls if n == getter)
        if g_args.strip() not in ('', 'void'):
            continue
        stateful.add(key)

    # The receiver switch is managed in the UI/navigation layer outside this C FFI, so it
    # deliberately has a getter and no cinder_set_rx_on counterpart here. Model it as a
    # state-backed getter explicitly; the scripted-return check in each stub still takes priority.
    if 'cinder_get_rx_on' in names:
        rx_args = next(a for _, n, a in decls if n == 'cinder_get_rx_on')
        if rx_args.strip() in ('', 'void'):
            stateful.add('rx_on')

    # Receiver codec preference is an App/navigation property with no C setter counterpart.
    # Keep the fake getter connected to scenario state so main.cpp exercises every policy.
    if 'cinder_get_rx_codec_pref' in names:
        rx_codec_args = next(a for _, n, a in decls if n == 'cinder_get_rx_codec_pref')
        if rx_codec_args.strip() in ('', 'void'):
            stateful.add('rx_codec_pref')

    out = ['// GENERATED by cinder-home/harness/gen_stubs.py — do not edit by hand.',
           '// Recording stubs for every C entry point main.cpp calls. See the generator for why.',
           '#include "harness.h"']
    # Include the real headers rather than re-declaring: a stub whose signature drifts from the
    # thing it replaces then fails to COMPILE instead of quietly mismatching at the ABI level.
    for h in HEADERS:
        out.append(f'#include "{root_rel(h)}"')
    out += ['', 'extern "C" {', '']
    for rt, name, args in sorted(decls, key=lambda d: d[1]):
        a = 'void' if args in ('', 'void') else args
        # Strip parameter names for the definition where they are unused, but keep the first int-ish
        # one so the trace can carry it — that is what makes "set_bt_on(0)" distinguishable from
        # "set_bt_on(1)" in an assertion.
        first_int = None
        if a != 'void':
            for part in a.split(','):
                part = part.strip()
                pm = re.match(r'^(?:const\s+)?(?:unsigned|signed)?\s*(?:int|long long|long|char)?\s+'
                              r'([a-z_][a-z0-9_]*)$', part)
                if pm:
                    first_int = pm.group(1)
                    break
        rv = DEFAULT_RETURN.get(name, default_return(rt))
        key = (name[len('cinder_set_'):] if name.startswith('cinder_set_')
               else name[len('cinder_get_'):] if name.startswith('cinder_get_') else None)
        is_setter = name.startswith('cinder_set_') and key in stateful
        is_getter = name.startswith('cinder_get_') and key in stateful
        out.append(f'{rt} {name}({a}) {{')
        # A per-call-site id cache — see cinder_harness_record_cached. These stubs are the hot path
        # of a long scenario (millions of calls), and interning the name on every one of them was
        # most of the cost of running it.
        out.append('    static int slot_ = -1;')
        if first_int:
            out.append(f'    cinder_harness_record_cached(&slot_, "{name}", (long long){first_int});')
        else:
            out.append(f'    cinder_harness_record_cached(&slot_, "{name}", 0);')
        # A scenario may say this call COSTS time (cinder_harness_script_delay). Guarded by a
        # global so the no-delay case — every scenario but the ones about backpressure — pays a
        # load rather than a locked lookup on a path that runs millions of times.
        out.append('    if (cinder_harness_delays_armed) cinder_harness_delay(slot_);')
        if is_setter:
            out.append(f'    cinder_harness_state_set("{key}", (long long){first_int});')
        out.append(f'    long long scripted = 0;')
        out.append(f'    if (cinder_harness_scripted("{name}", &scripted)) '
                   f'return {"" if rv is None else f"({rt})scripted"};')
        if is_getter:
            out.append(f'    return ({rt})cinder_harness_state_get("{key}", 0);')
        elif rv is not None:
            out.append(f'    return {rv};')
        out.append('}')
        out.append('')
    out += ['} // extern "C"']
    flags = next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--async=')), None)
    if flags:
        # Every header's declaration: the hand-written fakes are wrapped too.
        every = [(m.group(1).strip(), m.group(2), m.group(3).strip()) for h in HEADERS
                 if (root / h).exists() for m in map(DECL.match, (root / h).read_text().split('\n')) if m]
        wraps, names = hand_over(root, every)
        out += wraps
        pathlib.Path(flags).write_text(' '.join(f'-Wl,--wrap={n}' for n in names))
    print('\n'.join(out))
    print(f'// {len(decls)} stubs generated', file=sys.stderr)

main()
