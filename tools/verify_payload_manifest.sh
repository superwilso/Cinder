#!/usr/bin/env bash
# Verify that cinder-home/dist is the payload tools/release.sh actually checked.
#
#   tools/verify_payload_manifest.sh v1.2.3    check the manifest describes this tree AND that tag
#   tools/verify_payload_manifest.sh           check the hashes only (no tag assertion)
#   tools/verify_payload_manifest.sh --with-dev [v1.2.3]
#                                              ALSO the developer payload (cinder-home/dist/dev)
#
# THE PAYLOAD IS NOT IN GIT. Only its checksums are: tools/release.sh builds both channels, writes
# their lines into this manifest, and uploads the files (cinder-payload.tar.gz); tools/fetch_payload.sh
# downloads them and runs this, with --with-dev whenever the manifest lists the developer build.
# Manifests from before 0.3.22 list stable alone, hence the option.
#
# WHY THIS EXISTS. release.yml builds only the installer; the ARM payload it embeds is built by a
# maintainer because building it needs a glibc-2.23 cross toolchain not worth reproducing on a
# runner. tools/release.sh rebuilds that payload from source and refuses to tag
# unless every committed byte matches — real verification, and until now entirely OPT-IN, because
# `git tag && git push --tags` reaches the workflow directly. A stale dist/ then shipped as an
# installer full of last week's binaries, with a green tick and no warning.
# (docs/SHORTCOMINGS.md item 4 / D4: "real, correct, and opt-in".)
#
# The runner cannot repeat the comparison — no cross toolchain, by design. So release.sh records
# WHAT IT VERIFIED and this checks the record still describes the tree.
#
# AND IT IS A SCRIPT, not inlined YAML, for the reason this repo already learned the hard way when
# the linter gate was inlined: a check CI runs and a contributor cannot is a check that fails for
# the first time during a release. Run it locally; the workflow runs this exact file.
# (A line beginning "# shellcheck" would be read as a directive, hence the wording above.)
#
# NOT A SIGNATURE. Anyone who can push can rewrite the manifest. This closes the ACCIDENT — the
# forgotten step, the stale payload — which is the failure this project has actually had. The
# manifest's signature is checked by tools/sign_release.sh, and by every player that updates.
set -euo pipefail
cd "$(dirname "$0")/.."

WITH_DEV=
if [ "${1:-}" = --with-dev ]; then WITH_DEV=1; shift; fi
WANT_TAG="${1:-}"
M=cinder-home/dist/PAYLOAD.sha256
# The hash lines to check: stable's always, the developer payload's only with --with-dev.
entries() {
    if [ -n "$WITH_DEV" ]; then
        grep -E '^[0-9a-f]{64}  ' "$M"
    else
        grep -E '^[0-9a-f]{64}  ' "$M" | grep -v '  cinder-home/dist/dev/' || true
    fi
}

die() { printf '\033[1;31m✗ %s\033[0m\n' "$*" >&2; [ -n "${GITHUB_ACTIONS:-}" ] && echo "::error::$*"; exit 1; }
ok()  { printf '\033[1;32m✓\033[0m %s\n' "$*"; }

[ -f "$M" ] || die "$M is missing — this tree was not prepared with tools/release.sh${WANT_TAG:+ (run: tools/release.sh $WANT_TAG)}"

if [ -n "$WANT_TAG" ]; then
    have="$(awk '$1=="tag"{print $2}' "$M")"
    [ -n "$have" ] || die "manifest has no 'tag' line — it is malformed"
    [ "$have" = "$WANT_TAG" ] || die "manifest was verified for '$have' but this release is '$WANT_TAG' — the payload has not been re-verified (run: tools/release.sh $WANT_TAG)"
    ok "manifest was verified for $WANT_TAG"
fi

# A manifest with no hashes would otherwise "pass" — sha256sum -c on empty input succeeds.
n="$(entries | wc -l | tr -d ' ')"
[ "${n:-0}" -ge 1 ] || die "manifest lists no payload files — it is malformed"
if [ -n "$WITH_DEV" ]; then
    grep -q '  cinder-home/dist/dev/' "$M" \
        || die "--with-dev, but the manifest lists no developer payload — it was prepared without one"
fi

if ! entries | sha256sum -c --strict - ; then
    # NAME THE LIKELY CAUSE. "dist/ changed after it was verified" is true but was actively
    # misleading the one time this fired for real (v0.1.7, run 33643552973): nothing had changed —
    # `windows-latest` checks out with core.autocrlf=true and rewrote LF→CRLF in the two TEXT
    # members of the payload, while the binaries came through untouched. That signature — every
    # binary OK, only the text files FAILED — means line endings, not staleness, so say so.
    # `.gitattributes` marks cinder-home/dist/** as -text to prevent it; if this fires again with
    # the same shape, that file is missing or is not covering the member that failed.
    binfail=0; txtfail=0
    while read -r _ f; do
        [ -f "$f" ] || continue
        if grep -qIl '' "$f" 2>/dev/null; then txtfail=1; else binfail=1; fi
    done < <(entries | sha256sum -c --strict - 2>/dev/null | grep ': FAILED$' | sed 's/: FAILED$//' | sed 's/^/x /')
    if [ "$txtfail" = 1 ] && [ "$binfail" = 0 ]; then
        printf '\n  Only TEXT members failed and every binary passed. That is a line-ending\n'
        printf '  rewrite (Git core.autocrlf on a Windows runner), not a stale payload —\n'
        printf '  the bytes were changed in transit by the checkout. Check that\n'
        printf '  .gitattributes marks cinder-home/dist/** as -text.\n'
    fi
    die "a payload file does not match the manifest — dist/ changed after it was verified"
fi
ok "all $n payload files match the manifest"
