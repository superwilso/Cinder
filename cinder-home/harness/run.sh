#!/usr/bin/env bash
# run.sh — build and run the off-device harness.
#
# The harness links the REAL cinder-home/src/main.cpp against fake Sony services and a virtual
# clock, boots it, and asserts on the resulting call trace. It is the only place outside the
# Walkman itself where the app's bring-up sequence and its polling behaviour can be observed, and
# it needs no device, no cross-compiler and no network.
#
#   ./cinder-home/harness/run.sh              # every scenario
#   ./cinder-home/harness/run.sh boot         # one scenario
#   CINDER_HARNESS_TRACE=1 ./…/run.sh boot    # …and dump the full trace if it fails
#
# NOT a substitute for a device session. The fakes answer the way the RE notes say the services
# answer; where the notes are wrong the harness is confidently wrong with them. What it proves is
# that the app does the right thing GIVEN those answers — which is exactly the half that kept
# breaking.
set -u

cd "$(dirname "$0")/../.." || exit 1
# CINDER_HARNESS_REAL_FFI=1: link the real cinder-ffi (the Rust UI, built for this machine) in
# place of cinder.h's recording stubs, so main.cpp and the UI it drives run together. Only the
# `real-*` scenarios run by default: the rest assert on stub calls that are not there in this build.
REAL_FFI="${CINDER_HARNESS_REAL_FFI:-}"
# CINDER_HARNESS_APP=5 (with REAL_FFI): link v0.5's cinder-app5 instead (docs/PLAN_v0.5.md). What it
# does not export yet keeps its recording stub, so it can grow one function at a time.
FFI_CRATE=cinder-ffi
[ "${CINDER_HARNESS_APP:-}" = 5 ] && FFI_CRATE=cinder-app5
# Cargo builds into CARGO_TARGET_DIR when it is set (a relative one from player/, where cargo runs):
# link that build, not an older one.
case "${CARGO_TARGET_DIR:-}" in
    "") TARGET=player/target ;;
    /*) TARGET="$CARGO_TARGET_DIR" ;;
    *) TARGET="player/$CARGO_TARGET_DIR" ;;
esac
FFI_A="$TARGET/debug/lib${FFI_CRATE//-/_}.a"
# CINDER_HARNESS_ASYNC=1: build with the player's thread (player_worker.h), and hand the stubbed
# player calls to it as player_shim.cpp does (gen_stubs.py --async).
ASYNC="${CINDER_HARNESS_ASYNC:-}"
OUT="${CINDER_HARNESS_OUT:-$([ -n "$REAL_FFI" ] && echo ".harness-real${CINDER_HARNESS_APP:-}" || echo .harness)${ASYNC:+-async}}"
mkdir -p "$OUT" || exit 1

CXX="${CXX:-}"
if [ -z "$CXX" ]; then
    for c in clang++-18 clang++ g++; do command -v "$c" >/dev/null 2>&1 && { CXX="$c"; break; }; done
fi
[ -n "$CXX" ] || { echo "harness: no C++ compiler found" >&2; exit 1; }

INC=(-I "$OUT" -I cinder-home/harness -I cinder-home/src -I player/cinder-ffi/include
     -I cinder-audio/include -I cinder-audio/src)
# CINDER_HOST_SYNTAX_ONLY drops the two static_asserts that state 32-bit DEVICE struct layouts;
# they cannot hold on a 64-bit host and still fire on every real build. -Dmain= renames main.cpp's
# entry point so the harness can call it (and so the harness can own `main`).
# No -g by default: debug info roughly doubles the compile time of main.cpp and its in-place headers for a run
# whose output is a call trace, not a debugger session. CINDER_HARNESS_DEBUG=1 turns it back on.
CXXFLAGS=(-std=c++14 -O0 -DCINDER_HOST_SYNTAX_ONLY)
[ -n "${CINDER_HARNESS_DEBUG:-}" ] && CXXFLAGS+=(-g)
# CINDER_HARNESS_COVERAGE=1: gcov counters on every object, for "which lines did the scenarios run".
LDFLAGS=()
FFI_LIB=()
if [ -n "$REAL_FFI" ]; then
    CXXFLAGS+=(-DCINDER_HARNESS_REAL_FFI)
    (cd player && cargo build -q -p "$FFI_CRATE") || { echo "harness: FAILED to build $FFI_CRATE" >&2; exit 1; }
    FFI_LIB=("$FFI_A" -ldl -lm)
    export CINDER_FFI_HEADLESS=1   # frames go nowhere: there is no fb0 here
fi
[ "${CINDER_HARNESS_APP:-}" = 5 ] && CXXFLAGS+=(-DCINDER_APP5=1)
[ -n "$ASYNC" ] && CXXFLAGS+=(-DCINDER_ASYNC_PLAYER=1)
[ -n "${CINDER_HARNESS_COVERAGE:-}" ] && { CXXFLAGS+=(--coverage); LDFLAGS+=(--coverage); }

# The harness's own code is held to the same -Werror standard as the app it checks. Two exemptions,
# both structural rather than laziness:
#   -Wno-unused-private-field  easel_abi.hpp reserves storage the DEVICE ctor writes into and we
#                              must never touch. Unused is the whole point of it.
#   -Wno-unused-parameter      the generated stubs keep the real headers' parameter lists so a stub
#                              cannot drift from what it replaces, and ignore most of them.
WARN=(-Wall -Wextra -Werror)

echo "harness: $($CXX --version | head -1)"

# Regenerate both tables every run, from the sources they describe: a header that grows a function
# the app calls must not be able to leave a stale stub behind, and a vtable slot index that is
# corrected in main.cpp must not leave the harness naming the old method.
: > "$OUT/wrap.flags"
python3 cinder-home/harness/gen_stubs.py . ${REAL_FFI:+--no-ffi=$FFI_A} ${ASYNC:+--async="$OUT/wrap.flags"} \
    > "$OUT/stubs.cpp" || exit 1
read -ra WRAPS < "$OUT/wrap.flags"
python3 cinder-home/harness/gen_slotmap.py cinder-home/src/main.cpp > "$OUT/slotmap.h" || exit 1

build() { # build <out.o> <src> [extra flags...]
    local o="$1" src="$2"; shift 2
    "$CXX" -c "${CXXFLAGS[@]}" "$@" "${INC[@]}" -o "$o" "$src" || {
        echo "harness: FAILED to compile $src" >&2; exit 1; }
}

# main.cpp's warnings are already gated by tools/host_syntax_check.sh, which compiles it with
# -Werror in both channels; repeating that here would only slow the harness down.
build "$OUT/main.o"       cinder-home/src/main.cpp -Dmain=cinder_app_main
build "$OUT/bt_nfc.o"     cinder-home/src/bt_nfc.cpp
build "$OUT/preload_glue.o" cinder-home/src/preload_glue.cpp
build "$OUT/harness.o"    cinder-home/harness/harness.cpp   "${WARN[@]}"
build "$OUT/fake_easel.o" cinder-home/harness/fake_easel.cpp "${WARN[@]}" -Wno-unused-private-field
build "$OUT/fake_pst.o"   cinder-home/harness/fake_pst.cpp  "${WARN[@]}"
build "$OUT/fakefs.o"     cinder-home/harness/fakefs.cpp    "${WARN[@]}"
build "$OUT/fakeinput.o"  cinder-home/harness/fakeinput.cpp "${WARN[@]}"
build "$OUT/scenarios.o"  cinder-home/harness/scenarios.cpp "${WARN[@]}"
build "$OUT/stubs.o"      "$OUT/stubs.cpp"                  "${WARN[@]}" -Wno-unused-parameter

# An explicit list, not "$OUT"/*.o: a stray object left in the build directory (an exploratory
# scenario with its own main, say) would otherwise break the link with a duplicate-symbol error
# that says nothing about what is wrong.
"$CXX" -o "$OUT/harness" \
    "$OUT/main.o" "$OUT/bt_nfc.o" "$OUT/preload_glue.o" "$OUT/harness.o" "$OUT/fake_easel.o" "$OUT/fake_pst.o" \
    "$OUT/fakefs.o" "$OUT/fakeinput.o" \
    "$OUT/scenarios.o" "$OUT/stubs.o" "${FFI_LIB[@]}" "${LDFLAGS[@]}" -Wl,--wrap=pthread_create "${WRAPS[@]}" -lpthread || {
    echo "harness: FAILED to link" >&2; exit 1; }

if [ -n "$REAL_FFI" ] && [ "${CINDER_HARNESS_FIXTURE:-}" = 1 ]; then
    fixture=$(mktemp -d) || exit 1
    trap 'rm -rf -- "$fixture"' EXIT
    python3 cinder-home/harness/fixture.py "$fixture" || exit 1
    export CINDER_HARNESS_MAP="$fixture"
fi

if [ $# -gt 0 ]; then
    scenarios="$*"
else
    scenarios="$("$OUT/harness" list)"
    [ -n "$REAL_FFI" ] && scenarios="$(printf '%s\n' $scenarios | grep '^real-')"
fi

fails=0
passed=0
skipped=0
failed=""
for s in $scenarios; do
    # Each scenario boots the app, and main.cpp's bring-up is one-shot static state — so each
    # scenario gets its own process, not just its own reset.
    # A time limit: a scenario takes a second or two, and one that hangs (rapid-skip, 1 run in 3
    # on 11-08: the guard's real-time alarm lands inside a faked slow skip's wait) must fail, so
    # build.sh's retry runs, rather than leave the build waiting forever.
    status=0
    timeout 120 "$OUT/harness" "$s" || status=$?
    case "$status" in
        0) passed=$((passed + 1)) ;;
        77) skipped=$((skipped + 1)) ;;
        *)
            [ "$status" -eq 124 ] && echo "$s: FAILED"
            fails=$((fails + 1))
            failed="$failed $s" ;;
    esac
    echo
done

if [ "$fails" -ne 0 ]; then
    # Named here too: CI keeps the log's tail, and an unnamed failure that will not reproduce
    # (11-23, once in a full ci_checks run) cannot be chased.
    echo "harness: $fails scenario(s) FAILED:$failed"
    exit 1
fi
echo "harness: $passed passed, $skipped skipped"
if [ -n "$REAL_FFI" ] && [ "${CINDER_HARNESS_FIXTURE:-}" = 1 ]; then
    minimum=6
    [ "${CINDER_HARNESS_APP:-}" = 5 ] && minimum=9
    if [ "$skipped" -ne 0 ] || { [ "$#" -eq 0 ] && [ "$passed" -lt "$minimum" ]; }; then
        echo "harness: incomplete fixture coverage" >&2
        exit 1
    fi
fi
