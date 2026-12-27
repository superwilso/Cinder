#!/usr/bin/env bash
# ci_checks.sh — the ci.yml checks, here, in one go, before handing work over.
#
#   tools/ci_checks.sh            everything below, keeps going past a failure, summary at the end
#   tools/ci_checks.sh quick      skip the slow ones (release tests, the harness boots)
#   tools/ci_checks.sh player     one of three parts: player (its tests, then the harness boots),
#                    | crates     installer and rescue,
#                    | scripts    everything else. Start all three side by side to finish sooner.
#
# Mirrors .github/workflows/ci.yml on Linux: locales, cargo fmt / clippy / test for player,
# installer and rescue, the host syntax check, reuse check, shell selftests, shell lint, payload
# attributes, and the harness boot with the stub and the real UI. Not the payload build (that is
# tools/ci_local.sh) and not the Windows/macOS legs.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
QUICK=0; PART=all
case "${1:-}" in
    "") ;;
    quick) QUICK=1 ;;
    player | crates | scripts) PART="$1" ;;
    *) echo "usage: tools/ci_checks.sh [quick|player|crates|scripts]" >&2; exit 2 ;;
esac
part() { [ "$PART" = all ] || [ "$PART" = "$1" ]; }
LOG="$(mktemp)"; trap 'rm -f "$LOG"' EXIT
fails=()
step() {
    local name="$1"; shift
    printf '── %s\n' "$name"
    if ! "$@" >"$LOG" 2>&1; then
        grep -A 6 ' panicked at ' "$LOG" | head -n 60 # which tests: later crates push them out of the tail
        tail -n 25 "$LOG"
        fails+=("$name")
    fi
}
dirs=()
part player && dirs+=(player)
part crates && dirs+=(installer rescue)
for d in ${dirs[@]+"${dirs[@]}"}; do
    step "$d: fmt" bash -c "cd $d && cargo fmt --all -- --check"
    step "$d: clippy" bash -c "cd $d && cargo clippy -q --all-targets -- -D warnings"
    # A release build wraps a number that overflows and says nothing; GitHub's coverage job (a debug
    # build) panics on it. So the tests check for it here too.
    [ "$QUICK" = 1 ] || step "$d: test" bash -c "cd $d && CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test -q --release --no-fail-fast"
done
# The v0.5 player reads its languages from files (parts): that way of building, tested too.
part player && [ "$QUICK" = 0 ] && step "parts from files" bash tools/test_parts_files.sh
# v0.5's previews again, for words drawn past their box or over each other (golden5.txt runs in the tests).
part player && [ "$QUICK" = 0 ] && step "audit5" bash -c "cd player && CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo run -q --release -p cinder-host -- --audit5"
if part scripts; then
    step "locales" python3 tools/generate_locales.py --check
    step "new language" python3 -B tools/test_new_language.py
    step "themes bundle" python3 -B tools/bundle_themes.py --check
    step "parts install" bash cinder-home/tools/test_parts_install.sh
    step "shaping library" bash cinder-home/tools/test_shape_lib.sh
    step "host syntax" tools/host_syntax_check.sh
    step "app5 stubs" bash -c "python3 tools/gen_app5_stubs.py --self-test && python3 tools/gen_app5_stubs.py --check"
    step "ffi header" bash -c "python3 tools/check_ffi_header.py --self-test && python3 tools/check_ffi_header.py"
    step "licences" bash -c "python3 tools/third_party_licenses.py --check && python3 tools/third_party_licenses.py /dev/null"
    step "reuse" bash -c "python3 tools/reuse_check.py --self-test && python3 tools/reuse_check.py"
    step "selftests" bash cinder-home/tools/selftests.sh
    step "fake media server" python3 -B tools/fake_media_server.py --selftest
    step "fake speaker" python3 -B tools/fake_speaker.py --selftest
    step "daylog" python3 -B tools/daylog.py --selftest
    step "wait for ci" bash tools/wait_for_ci.sh --selftest
    step "sign release" bash tools/sign_release.sh --selftest
    command -v shellcheck >/dev/null && step "shell lint" tools/shell_check.sh
    step "payload attrs" tools/check_payload_attrs.sh
fi
if part player && [ "$QUICK" = 0 ]; then
    step "harness (stub UI)" cinder-home/harness/run.sh
    step "harness (stub UI, player thread)" env CINDER_HARNESS_ASYNC=1 cinder-home/harness/run.sh
    step "harness (real UI)" env CINDER_HARNESS_FIXTURE=1 CINDER_HARNESS_REAL_FFI=1 cinder-home/harness/run.sh
    step "harness (v0.5)" env CINDER_HARNESS_FIXTURE=1 CINDER_HARNESS_APP=5 CINDER_HARNESS_REAL_FFI=1 cinder-home/harness/run.sh
    step "harness (v0.5, player thread)" env CINDER_HARNESS_FIXTURE=1 CINDER_HARNESS_APP=5 CINDER_HARNESS_REAL_FFI=1 CINDER_HARNESS_ASYNC=1 cinder-home/harness/run.sh
fi
if [ ${#fails[@]} -eq 0 ]; then echo "ci_checks ($PART): all passed"; else
    printf 'ci_checks: FAILED — %s\n' "${fails[@]}"; exit 1; fi
