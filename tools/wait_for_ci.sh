#!/usr/bin/env bash
# wait_for_ci.sh — wait until ci.yml has passed for one commit.
#
#   tools/wait_for_ci.sh SHA         exit 0 once it passed; 1 if it failed, was cancelled, never ran, or took too long
#   tools/wait_for_ci.sh --selftest  the same against a stand-in `gh`
#
# edge.yml runs it just before it replaces the public downloads. On 2026-12-23 it did not wait: the
# coverage job failed at 13:54 UTC, and Edge published that same commit at 14:01.
#
# Only runs of a push to main count: the weekly run tests nothing but the dependencies, and a pull
# request's run is of another commit. A failed run that is run again and passes counts as passed.
# Needs `gh` signed in (GH_TOKEN with actions: read) and GITHUB_REPOSITORY, both set on a runner.
set -euo pipefail

EVERY="${CI_WAIT_EVERY_S:-30}"
# How many looks: ci.yml takes 15 to 25 minutes, and a macOS runner can be slow to come.
LOOKS="${CI_WAIT_LOOKS:-120}"
# A push starts its run within seconds. None after this many looks means there will not be one.
LOOKS_FOR_A_RUN="${CI_WAIT_LOOKS_FOR_A_RUN:-10}"

wait_for() {
    local sha="$1" look state=""
    for ((look = 1; look <= LOOKS; look++)); do
        # One failed call is GitHub's, not the commit's: look again.
        state="$(gh run list -R "$GITHUB_REPOSITORY" --workflow ci.yml --commit "$sha" --event push -L 1 \
            --json status,conclusion,url -q '.[] | "\(.status) \(.conclusion) \(.url)"')" || state="unreachable"
        case "$state" in
            "completed success "*) echo "ci passed for ${sha:0:7}"; return 0 ;;
            "completed "*) echo "::error::ci did not pass for ${sha:0:7}: ${state#completed }. Nothing was published."; return 1 ;;
            "") if ((look >= LOOKS_FOR_A_RUN)); then
                    echo "::error::ci never ran for ${sha:0:7}. Nothing was published."; return 1
                fi ;;
        esac
        ((look == LOOKS)) || sleep "$EVERY"
    done
    echo "::error::ci had not finished for ${sha:0:7} (${state:-no run}). Nothing was published."
    return 1
}

selftest() {
    local dir; dir="$(mktemp -d)"
    trap 'rm -rf "$dir"' RETURN
    # Answers with the next line of $dir/says each time, then the last one for ever. "down" = no answer.
    cat >"$dir/gh" <<'GH'
#!/usr/bin/env bash
d="$(dirname "$0")"
echo "$*" >>"$d/asked"
n="$(wc -l <"$d/asked")"; last="$(wc -l <"$d/says")"
line="$(sed -n "$((n < last ? n : last))p" "$d/says")"
[ "$line" = down ] && exit 1
[ -z "$line" ] || echo "$line"
GH
    chmod +x "$dir/gh"
    local bad=0
    try() { # NAME WANT-EXIT WANT-LOOKS SAYS…
        local name="$1" want="$2" looks="$3" got=0; shift 3
        printf '%s\n' "$@" >"$dir/says"; : >"$dir/asked"
        PATH="$dir:$PATH" GITHUB_REPOSITORY=o/r CI_WAIT_EVERY_S=0 CI_WAIT_LOOKS=5 CI_WAIT_LOOKS_FOR_A_RUN=3 \
            bash "$0" 0123456789abcdef >"$dir/out" || got=$?
        if [ "$got" = "$want" ] && [ "$(wc -l <"$dir/asked")" = "$looks" ]; then echo "ok   $name"
        else echo "FAIL $name: exit $got after $(wc -l <"$dir/asked") looks"; cat "$dir/out"; bad=1; fi
    }
    try "passed"                      0 1 "completed success u"
    try "failed"                      1 1 "completed failure u"
    try "cancelled"                   1 1 "completed cancelled u"
    try "waits for it to finish"      0 3 "queued  u" "in_progress  u" "completed success u"
    try "fails after a wait"          1 2 "in_progress  u" "completed failure u"
    try "never finishes"              1 5 "in_progress  u"
    try "no run"                      1 3 ""
    try "a run that starts late"      0 3 "" "queued  u" "completed success u"
    try "one call that fails"         0 2 "down" "completed success u"
    try "GitHub does not answer"      1 5 "down"
    grep -q -- '--workflow ci.yml --commit 0123456789abcdef --event push' "$dir/asked" || { echo "FAIL asks for the wrong run"; bad=1; }
    return "$bad"
}

case "${1:-}" in
    --selftest) selftest ;;
    ????????*)  wait_for "$1" ;;
    *) echo "usage: tools/wait_for_ci.sh SHA | --selftest" >&2; exit 2 ;;
esac
