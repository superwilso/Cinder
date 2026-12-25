#!/usr/bin/env bash
# edge.sh — publish an untested build of the latest commit as the rolling `edge` pre-release.
#
#   tools/edge.sh             build HEAD's payload here, upload it, have GitHub build the installers
#   tools/edge.sh --dry-run   build and pack the payload only; upload nothing, start nothing
#
# WHY HALF HERE AND HALF ON GITHUB. The player's binaries link against Sony's own libraries, so
# they can only be built on a maintainer's machine (cinder-home/build.sh); the installers can only
# be built for every platform on GitHub's runners (macOS needs Apple's toolchain). So this builds
# the payload exactly as tools/release.sh does, packs it with the commit it came from and a
# checksum list, uploads it to a DRAFT release (`edge-payload`, visible to maintainers only), and
# starts .github/workflows/edge.yml. That workflow checks out the same commit, unpacks the payload
# into it, builds the Windows, Linux and macOS installers as release.yml does, and replaces the
# downloads on the public `edge` pre-release, once CI has passed for that commit.
#
# What it is not: a release. No version bump, no changelog fold, no tag a user's installer will
# ever see — the installer's update check reads releases/latest, which skips pre-releases.
set -euo pipefail
cd "$(dirname "$0")/.."
unset CINDER_APP CINDER_ASYNC_PLAYER   # what a release would hold: build.sh's defaults

DRY=
case "${1:-}" in
    "") ;;
    --dry-run) DRY=1 ;;
    *) echo "usage: tools/edge.sh [--dry-run]" >&2; exit 2 ;;
esac
die() { echo "edge: $*" >&2; exit 1; }

SHA="$(git rev-parse HEAD)"
SHORT="${SHA:0:7}"

# The workflow builds from a checkout of THIS commit, so the payload must come from exactly it
# (no uncommitted edits) and the commit must be the newest on GitHub's main: the workflow builds
# what main holds when it starts. A dry run uploads nothing, so it builds whatever the tree holds.
on_main() { [ "$(git ls-remote origin refs/heads/main | cut -f1)" = "$SHA" ]; }
if [ -z "$DRY" ]; then
    [ -z "$(git status --porcelain --untracked-files=no)" ] || die "uncommitted changes — commit or stash them first"
    on_main || die "$SHORT is not the newest commit on GitHub's main — push it, or pull, first"
fi

WORK="$(mktemp -d)"
LOG="$WORK/build.log"
trap '[ -n "$DRY" ] || rm -rf "$WORK"' EXIT

echo "edge: building the payload for $SHORT, stable and developer (log: $LOG) …"
# Both channels, each with the same three steps tools/release.sh runs: the installers carry both,
# and the person installing picks one (the `channel` entry in components.conf).
mkdir "$WORK/p"
for ch in stable dev; do
    bash cinder-home/build.sh "$ch" >>"$LOG" 2>&1 || { tail -20 "$LOG"; die "$ch build failed"; }
    for model in nw-a50 nw-wm1a; do
        bash cinder-home/tools/pack_upg.sh "$ch" "$model" >>"$LOG" 2>&1 \
            || { tail -20 "$LOG"; die "pack_upg $ch $model failed"; }
    done
    bash tools/check_arm_payload.sh "cinder-home/dist/$ch" >>"$LOG" 2>&1 \
        || { tail -20 "$LOG"; die "the $ch payload does not fit the player (check_arm_payload.sh)"; }
    cp -a "cinder-home/dist/$ch" "$WORK/p/$ch"
done

# Pack: both payloads, the commit they came from, and a checksum list the workflow verifies.
echo "$SHA" >"$WORK/p/EDGE_COMMIT"
( cd "$WORK/p" && find stable dev -type f | LC_ALL=C sort | xargs sha256sum >SHA256SUMS )
tar -czf "$WORK/edge-payload.tar.gz" -C "$WORK/p" EDGE_COMMIT SHA256SUMS stable dev
echo "edge: payload packed — $(du -h "$WORK/edge-payload.tar.gz" | cut -f1), $(wc -l <"$WORK/p/SHA256SUMS") files"

if [ -n "$DRY" ]; then
    echo "edge: dry run — nothing uploaded; the payload is at $WORK/edge-payload.tar.gz"
    exit 0
fi

on_main || die "main moved on during the build — run this again on the new commit"

# The transport: a draft release, so the public edge page only ever lists installers.
if ! gh release view edge-payload >/dev/null 2>&1; then
    gh release create edge-payload --draft --title "edge payload (for the edge workflow, not for download)" \
        --notes "Uploaded by tools/edge.sh and read by .github/workflows/edge.yml. Not for installing." >/dev/null
fi
gh release upload edge-payload "$WORK/edge-payload.tar.gz" --clobber
gh workflow run edge.yml -f sha="$SHA"
echo "edge: uploaded and started the edge workflow for $SHORT"
echo "      watch it:  gh run watch \$(gh run list --workflow edge.yml -L1 --json databaseId -q '.[0].databaseId')"
echo "      it publishes only once CI has passed for $SHORT"
echo "      result:    https://github.com/superwilso/Cinder/releases/tag/edge"
