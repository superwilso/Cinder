#!/usr/bin/env bash
# Cut a release: prepare everything in ONE pass, then tag and push.
#
# WHY A SCRIPT AND NOT "git tag && git push". The release workflow builds ONLY the installer. The
# ARM payload it embeds — cinder-home, the setuid helpers, the .UPG — is built HERE, because
# building it needs a glibc-2.23 + libc++-3.9.0 cross toolchain matched to the player's runtime,
# which is not worth reproducing on a hosted runner.
#
# That split has one failure mode, and it is silent: tag a commit whose payload is STALE and the
# release ships an installer full of last week's binaries, with a green tick and no warning. This
# script exists to make that impossible — it rebuilds from source, commits the checksums of what it
# built (cinder-home/dist/PAYLOAD.sha256; the binaries themselves are not in git), and uploads the
# files for release.yml, which refuses any byte the manifest does not describe.
#
#   tools/release.sh v1.2.3            prepare, or (once that is committed) tag and push
#   tools/release.sh v1.2.3 --dry-run  say what would change; edit nothing, tag nothing
#
# --dry-run makes no edits and creates no tag. It does still REBUILD cinder-home/dist/stable,
# because rebuilding is how "is the committed payload stale?" is answered at all — there is no
# way to check that without producing the bytes to compare. Nothing else is written.
#
# ── TWO RUNS, ONE COMMIT ────────────────────────────────────────────────────────────────────────
# It used to take three. Each of the version bump, the payload rebuild and the manifest was its own
# "stop, commit, re-run" — so cutting v0.1.6 cost three commits (3b67cd4, e892627, aefbca6), and
# each stop re-ran the multi-minute cross build to discover the next thing that also needed
# committing. Now PREPARE does the whole job in one pass:
#
#     run 1   bump the version, rebuild the payload, roll the changelog, write the manifest
#             → review the diff, `git add -A && git commit` (the script prints the command)
#     run 2   everything already matches → verify, tag, push
#
# It still never commits. Staging and committing stays yours — the diff is the last point at which
# a human looks at what is about to ship, and that is worth keeping.

set -euo pipefail
cd "$(dirname "$0")/.."
unset CINDER_APP CINDER_ASYNC_PLAYER   # a release is build.sh's defaults: v0.5
export CINDER_BUILD=   # no commit in the files: they are built before the commit and after it

TAG="${1:-}"
DRY=""
[ "${2:-}" = "--dry-run" ] && DRY=1

die() { printf '\n\033[1;31m✗ %s\033[0m\n' "$*" >&2; exit 1; }
ok()  { printf '\033[1;32m✓\033[0m %s\n' "$*"; }
note(){ printf '  %s\n' "$*"; }
act() { printf '\033[1;33m~\033[0m %s\n' "$*"; }
# Join "${CHANGED[@]}" with ", ". `IFS=', '` looks like it does this and does not: parameter
# expansion uses only the FIRST character of IFS, so the summary came out comma-jammed.
joined() { local out="" x; for x in "$@"; do out="${out:+$out, }$x"; done; printf '%s' "$out"; }

[ -n "$TAG" ] || die "usage: tools/release.sh vX.Y.Z [--dry-run]"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] \
    || die "tag must look like v1.2.3 or v1.2.3-rc1 — the workflow only triggers on 'v*'"

VER="${TAG#v}"; VER="${VER%%-*}"

# A tag that exists only on THIS machine is a push that did not go through — the pre-push hook
# refused it (v0.3.12's first attempt: stale golden hashes), and the tag was left behind at a commit
# that is not the release any more. It was never published, so it is re-made at the release commit
# in step 8. A tag the remote has is a release people may already have downloaded: never move it.
STALE_TAG=""
if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    REMOTE_TAG="$(git ls-remote --tags origin "refs/tags/$TAG")" \
        || die "$TAG exists here, and origin could not be asked whether it was pushed — check the network, or if you know it never was: git tag -d $TAG"
    [ -n "$REMOTE_TAG" ] && die "$TAG is already on origin — pick a new version"
    STALE_TAG=1
    note "$TAG exists only on this machine (a push that did not go through) — it is re-made at the release commit"
fi

# What this run changed, so the summary at the end can name it. A release that needed nothing
# changed is the second run, and that is the one that tags.
CHANGED=()

# The tree may be dirty going IN — that is the normal state when you have just written the
# changelog entry for the release you are cutting. What matters is that it is clean when we tag,
# which is checked at the end, after everything below has had its say.
DIRTY_AT_START=""
[ -n "$(git status --porcelain)" ] && DIRTY_AT_START=1

# ── 1. the installer's version must match the tag ───────────────────────────────────────────
HAVE="$(grep -m1 '^version' installer/Cargo.toml | cut -d'"' -f2)"
if [ "$HAVE" != "$VER" ]; then
    if [ -z "$DRY" ]; then
        sed -i "0,/^version = \"$HAVE\"$/s//version = \"$VER\"/" installer/Cargo.toml
        sed -i "/^name = \"cinder-installer\"$/,/^version = / s/^version = \".*\"$/version = \"$VER\"/" installer/Cargo.lock
    fi
    act "installer version $HAVE → $VER (Cargo.toml + Cargo.lock)${DRY:+  [would]}"
    CHANGED+=("installer version")
else
    ok "installer version $HAVE matches $TAG"
fi

# ── 1b. the version the PLAYER shows must match the tag too ─────────────────────────────────
# The Settings "Firmware" row is the only place a person can read which build is on their player,
# and until 0.3.12 it said "CINDER 1.0 · RUST" on every stable release ever cut. One macro in
# cinder-ui is the source; bump it here or the screen starts lying again the first time it drifts.
# The FULL tag, -rcN included (0.4.1-rc2): Cargo keeps the plain number, but the player has to
# know it is a pre-release, or the Wi-Fi updater sees 0.4.1-rc2 and 0.4.1 as the same version and
# never offers the final to anyone who tested its candidates (net.rs `newer`, 2026-11-09).
UI_VER="${TAG#v}"
UI_VER_FILE=player/cinder-ui/src/settings.rs
UI_HAVE="$(sed -n 's/^macro_rules! cinder_version { () => { "\(.*\)" } }$/\1/p' "$UI_VER_FILE")"
if [ -z "$UI_HAVE" ]; then
    die "$UI_VER_FILE has no cinder_version! macro line to bump — did its shape change?"
fi
if [ "$UI_HAVE" != "$UI_VER" ]; then
    [ -z "$DRY" ] && sed -i "s/^macro_rules! cinder_version { () => { \"$UI_HAVE\" } }$/macro_rules! cinder_version { () => { \"$UI_VER\" } }/" "$UI_VER_FILE"
    act "player version $UI_HAVE → $UI_VER ($UI_VER_FILE)${DRY:+  [would]}"
    CHANGED+=("player version")
else
    ok "player version $UI_HAVE matches $TAG"
fi

# ── 2. roll the changelog's [Unreleased] section into this version ──────────────────────────
# The release body links CHANGELOG.md for "the curated entry for this version", so shipping a tag
# whose notes are still filed under [Unreleased] means the link lands on nothing. Rolling it is
# mechanical — a heading, a date and two link definitions — which is exactly the kind of step that
# gets forgotten at the end of a release rather than the kind worth doing by hand.
#
# Rolled ONCE per version. On a later run the [X.Y.Z] heading already exists (rc1 made it), and
# whatever has gone under [Unreleased] since is MERGED into it, subsection by subsection, newest
# first. Before 2026-10-28 that run was a no-op, and everything added between rc1 and the release
# shipped in v0.3.21 still filed under [Unreleased].
CL=CHANGELOG.md
# fold_into VER FILE: move [Unreleased]'s entries into the existing [VER] section, on stdout.
fold_into() {
    awk -v ver="$1" '
        function trim(s) { sub(/^\n+/, "", s); sub(/\n+$/, "\n", s); return s }
        function rest(   i, h) {
            for (i = 1; i <= n; i++) { h = order[i]; if (!(h in used)) { print h; print ""; printf "%s", trim(body[h]); print ""; used[h] = 1 } }
        }
        NR == FNR {
            if ($0 ~ /^## \[Unreleased\]/) { inU = 1; next }
            if (inU && $0 ~ /^## \[/) inU = 0
            if (inU && $0 ~ /^### /) { h = $0; order[++n] = h; next }
            if (inU) body[h] = body[h] $0 "\n"
            next
        }
        /^## \[Unreleased\]/ { print; print ""; skipU = 1; next }
        skipU && /^## \[/ { skipU = 0 }
        skipU { next }
        index($0, "## [" ver "]") == 1 {
            print; inV = 1
            if (trim(body[""]) != "") { print ""; printf "%s", trim(body[""]) }
            used[""] = 1; next
        }
        inV && /^## \[/ { rest(); inV = 0 }
        inV && /^### / && ($0 in body) { print; pend = $0; used[$0] = 1; next }
        pend != "" && /^$/ { print; printf "%s", trim(body[pend]); pend = ""; next }
        { print }
        END { if (inV) rest() }
    ' "$2" "$2"
}
UNREL="$(awk '/^## \[Unreleased\]/{f=1;next} /^## \[/{f=0} f' "$CL" | tr -d '[:space:]')"
if grep -q "^## \[$VER\]" "$CL" && [ -z "$UNREL" ]; then
    ok "changelog already has a [$VER] section"
elif grep -q "^## \[$VER\]" "$CL"; then
    # --dry-run edits nothing — this branch used to fold the file for real (seen 2026-11-03).
    if [ -n "$DRY" ]; then
        act "changelog: [Unreleased] would be merged into the existing [$VER] section  [would]"
    else
        fold_into "$VER" "$CL" > "$CL.tmp" && mv "$CL.tmp" "$CL"
        ok "changelog: [Unreleased] merged into the existing [$VER] section"
    fi
    CHANGED+=("changelog")
elif ! grep -q '^## \[Unreleased\]' "$CL"; then
    note "changelog has no [Unreleased] section — leaving it alone"
else
    # Anything between [Unreleased] and the next version heading. Whitespace-only means there is
    # nothing to release under this version, which is worth stopping for rather than cutting a
    # release whose notes are an empty heading.
    BODY="$(awk '/^## \[Unreleased\]/{f=1;next} /^## \[/{f=0} f' "$CL" | tr -d '[:space:]')"
    [ -n "$BODY" ] || die "CHANGELOG.md's [Unreleased] section is empty — write the entry for $TAG first"

    # sed, not awk's 3-argument match(): that form is a GNU extension, and this script is the one
    # a contributor runs on whatever awk their machine has.
    PREV="$(sed -n 's/^## \[\([0-9]\+\.[0-9]\+\.[0-9]\+\)\].*/\1/p' "$CL" | head -1)"
    # The compare-URL base, read from the existing link definitions rather than hard-coded: this
    # file is the only place the repo URL appears and a fork should not have to edit the script.
    BASE="$(awk -F': ' '/^\[Unreleased\]: /{print $2; exit}' "$CL" | sed 's#/compare/.*##;s#/releases/tag/.*##')"
    TODAY="$(date +%F)"

    # New empty [Unreleased] above the version being cut, so the next change has somewhere to go.
    awk -v ver="$VER" -v today="$TODAY" '
        /^## \[Unreleased\]/ { print "## [Unreleased]"; print ""; print "## [" ver "] — " today; next }
        { print }
    ' "$CL" > "$CL.tmp"

    # Link definitions: [Unreleased] now compares against THIS tag, and this tag gets its own line.
    if [ -n "$BASE" ] && [ -n "$PREV" ]; then
        awk -v ver="$VER" -v prev="$PREV" -v base="$BASE" -v tag="$TAG" '
            /^\[Unreleased\]: / {
                print "[Unreleased]: " base "/compare/" tag "...HEAD"
                print "[" ver "]: " base "/compare/v" prev "..." tag
                next
            }
            { print }
        ' "$CL.tmp" > "$CL.tmp2" && mv "$CL.tmp2" "$CL.tmp"
    fi
    if [ -n "$DRY" ]; then rm -f "$CL.tmp"; else mv "$CL.tmp" "$CL"; fi
    act "changelog: [Unreleased] → [$VER] — $TODAY (and a fresh [Unreleased] above it)${DRY:+  [would]}"
    CHANGED+=("changelog")
fi
# A stable tag cut from a section an -rc made: date it today and point its links at the stable tag,
# not the rc (v0.4.1 shipped dated 11-08 with -rc1 links). Plain sed + tmp file, not sed -i (BSD).
if [[ "$TAG" != *-* ]] && grep -q "^## \[$VER\] — " "$CL" \
    && { ! grep -q "^## \[$VER\] — $(date +%F)\$" "$CL" || grep -qE "^\[(Unreleased|$VER)\]: .*v$VER-rc" "$CL"; }; then
    if [ -n "$DRY" ]; then
        act "changelog: [$VER] dated $(date +%F), links moved off the rc tag  [would]"
    else
        sed -E "s/^## \[$VER\] — .*/## [$VER] — $(date +%F)/; /^\[(Unreleased|$VER)\]: /s#v$VER-rc[0-9]+#$TAG#" \
            "$CL" > "$CL.tmp" && mv "$CL.tmp" "$CL"
        ok "changelog: [$VER] dated $(date +%F), links moved off the rc tag"
    fi
    CHANGED+=("changelog")
fi

# ── 3. rebuild the payload, so what ships is what the tree produces ─────────────────────────
# This is the whole point of the script. If the build comes out different from what the manifest
# records, the manifest is rewritten in step 5 and joins the single commit at the end — rather than
# stopping to demand a commit of its own.
# THE COMPONENT DEFAULTS, WRITTEN FRESH. build.sh only creates dist/<channel>/cinder_components.conf
# when it is missing, so the shipped copy was whatever an early build left: v0.4.2-rc2 carried one
# from before the Wi-Fi, AAC and language options, and the payload workflow's clean build could
# never match it (2026-11-14). The installer writes its own from the answers; this copy is the
# defaults, so a release writes the defaults. The old file goes first: --defaults only skips the
# questions, and keeps whatever the file already chose (v0.4.2-rc3 shipped a dev copy with Library
# search on, and the payload workflow's clean build, which has search off, did not match it).
for ch in stable dev; do
    rm -f "cinder-home/dist/$ch/cinder_components.conf"
    bash cinder-home/tools/configure.sh "$ch" --defaults >/dev/null \
        || die "configure.sh $ch --defaults failed"
done
note "rebuilding the stable channel …"
bash cinder-home/build.sh stable >/tmp/cinder-release-build.log 2>&1 \
    || { tail -20 /tmp/cinder-release-build.log; die "build failed — see /tmp/cinder-release-build.log"; }

# AND REPACK THE .UPGs. build.sh does not do this — it ends by PRINTING "next: pack_upg.sh" — so
# for as long as this step was `build.sh` alone, the byte-for-byte check that exists to catch a
# stale payload could not see the two files most likely to be stale.
#
# That is not hypothetical. A .UPG only changes when a deploy script changes, which makes it the
# one artefact nobody thinks to rebuild: on 2026-09-10 a fix to install_cinderhome.sh had been
# committed for hours with the packed cinder_home_install.upg still holding the version before it.
# It would have shipped, verified, with a green tick — because the verification rebuilt the
# binaries beside it and never the package itself.
# Twice: once per key. A player running Walkman One answers with the NW-WM1A's, and the installer
# stages the package its key opens (installer/src/stage.rs, read_kas).
for model in nw-a50 nw-wm1a; do
    bash cinder-home/tools/pack_upg.sh stable "$model" >>/tmp/cinder-release-build.log 2>&1 \
        || { tail -20 /tmp/cinder-release-build.log; die "pack_upg $model failed — see /tmp/cinder-release-build.log"; }
done

# AND THE DEVELOPER BUILD. Every installer carries both channels and the person installing picks
# one (the `channel` entry in components.conf). Like stable, only its checksums are committed (the
# manifest below); the files are uploaded with stable's just before the tag is pushed (step 8).
# The build is reproducible, so run 2 writes the same checksums run 1 did.
note "building the developer channel …"
bash cinder-home/build.sh dev >>/tmp/cinder-release-build.log 2>&1 \
    || { tail -20 /tmp/cinder-release-build.log; die "dev build failed — see /tmp/cinder-release-build.log"; }
for model in nw-a50 nw-wm1a; do
    bash cinder-home/tools/pack_upg.sh dev "$model" >>/tmp/cinder-release-build.log 2>&1 \
        || { tail -20 /tmp/cinder-release-build.log; die "pack_upg dev $model failed — see /tmp/cinder-release-build.log"; }
done
bash tools/check_arm_payload.sh cinder-home/dist/dev >>/tmp/cinder-release-build.log 2>&1 \
    || { tail -20 /tmp/cinder-release-build.log; die "the developer payload does not fit the player — see /tmp/cinder-release-build.log"; }
ok "developer channel built"


# ── 3a. the README says how big the app is ──────────────────────────────────────────────────
# It said 6 MB until the app was 9. The program the player runs, in whole MB, from the build above.
SIZE_MB="$(( ($(stat -c%s cinder-home/dist/stable/cinder-home) + 500000) / 1000000 ))"
SIZE_HAVE="$(sed -n 's/.*takes up around \([0-9]\+\) MB.*/\1/p' README.md)"
if [ -z "$SIZE_HAVE" ]; then
    note "README.md no longer says how big the app is"
elif [ "$SIZE_HAVE" != "$SIZE_MB" ]; then
    [ -z "$DRY" ] && sed -i "s/takes up around $SIZE_HAVE MB/takes up around $SIZE_MB MB/" README.md
    act "README: the app is $SIZE_HAVE → $SIZE_MB MB${DRY:+  [would]}"
    CHANGED+=("README size")
else
    ok "README says $SIZE_MB MB, as built"
fi

# ── 3b. the README's screenshots must show the UI this release ships ────────────────────────
# They are cinder-host previews copied into docs/screenshots, and for as long as copying them was a
# manual step nobody took, the README showed a UI two releases old. Same shape as the payload
# above: re-render, and anything that changed joins the one release commit.
note "re-rendering the README screenshots …"
if [ -n "$DRY" ]; then
    set +e; tools/render_screenshots.sh --check >/tmp/cinder-release-shots.log 2>&1; shots=$?; set -e
    case "$shots" in
        0) ok "README screenshots match the current UI" ;;
        1) act "README screenshots are stale — preparing would re-render them"
           CHANGED+=("README screenshots") ;;
        *) tail -5 /tmp/cinder-release-shots.log; die "could not render the README screenshots — see /tmp/cinder-release-shots.log" ;;
    esac
else
    tools/render_screenshots.sh >/tmp/cinder-release-shots.log 2>&1 \
        || { tail -5 /tmp/cinder-release-shots.log; die "could not render the README screenshots — see /tmp/cinder-release-shots.log"; }
    if [ -n "$(git status --porcelain docs/screenshots)" ]; then
        act "README screenshots re-rendered from the current UI"
        CHANGED+=("README screenshots")
    else
        ok "README screenshots match the current UI"
    fi
fi

# ── 3c. and its pictures of the installer, when this machine can draw them ──────────────────
# Those come from the real Win32 window, so they need the Windows under WSL; anywhere else they are
# left as they are and this says so. Never fatal: a stale picture of a dialog is no reason to stop a
# release, and the pixels differ between machines, so there is nothing to --check against. Run
# through bash so a checkout without the executable bit cannot fail it with 126.
if [ -z "$DRY" ]; then
    note "re-rendering the installer screenshots …"
    set +e; bash tools/render_installer_screenshots.sh >/tmp/cinder-release-installer-shots.log 2>&1; ishots=$?; set -e
    case "$ishots" in
        0) if [ -n "$(git status --porcelain -- 'docs/screenshots/installer-*.png')" ]; then
               act "installer screenshots re-rendered from the real window"
               CHANGED+=("installer screenshots")
           else
               ok "installer screenshots unchanged"
           fi ;;
        3) note "installer screenshots left as they are: this machine has no Windows interop" ;;
        *) note "could not render the installer screenshots (see /tmp/cinder-release-installer-shots.log); left as they are" ;;
    esac
else
    note "installer screenshots: re-rendered when preparing, on a machine with Windows interop"
fi

# ── 3d. the recorded pictures must follow the version bump ──────────────────────────────────
# The Settings "Firmware" row prints the version, so step 1b repaints every preview that shows it —
# seven in 0.3.12: both Settings confirm dialogs, device_scrolled and uiscale_*_settings_bottom. The
# pre-push hook compares every preview against golden.txt, so a prepare that bumped the version
# without re-blessing made a release commit the push then refused (v0.3.12's first attempt). The
# tree was blessed before the bump, so what moves here is the version row; the list is printed so
# the diff review can see it is only that.
# v0.5's scenes (cinder-app5) need nothing: its tests show a fixed version.
GOLDEN=player/cinder-host/golden.txt
if [ -n "$DRY" ]; then
    if [ "$UI_HAVE" != "$UI_VER" ]; then
        act "golden previews: preparing would re-bless the ones that show the version"
        CHANGED+=("golden previews")
    fi
else
    (cd player && cargo run -q -p cinder-host -- --bless) >/tmp/cinder-release-golden.log 2>&1 \
        || { tail -5 /tmp/cinder-release-golden.log; die "could not render the previews — see /tmp/cinder-release-golden.log"; }
    MOVED="$(git diff -U0 -- "$GOLDEN" | sed -n 's/^+[0-9a-f]\{16\} //p')"
    if [ -n "$MOVED" ]; then
        act "golden previews re-blessed: $(joined $MOVED)"
        CHANGED+=("golden previews")
    else
        ok "golden previews match the current UI"
    fi
fi

# ── 4. every file the installer embeds must exist ───────────────────────────────────────────
# build.rs fails loudly on a missing payload, but failing HERE names the file and costs no CI run.
# One list, used by both the existence check and the manifest below — they drifted apart as two
# copies of the same ten lines, which is one edit away from a manifest that verifies nine files.
#
# EVERY file installer/build.rs marks `required` belongs here. cinder-fm, cinder-voltable and
# cinder-battery were absent for as long as they have existed: all three are embedded in every
# installer, two of them are installed setuid-root, and none of them was covered by the manifest —
# so a stale or edited copy of any of the three passed verification and shipped.
PAYLOAD_FILES=(
    cinder-home/dist/stable/cinder-home
    cinder-home/dist/stable/cinder-umount
    cinder-home/dist/stable/cinder-power
    cinder-home/dist/stable/cinder-msc
    cinder-home/dist/stable/cinder-clock
    cinder-home/dist/stable/cinder-fm
    cinder-home/dist/stable/cinder-voltable
    cinder-home/dist/stable/cinder-battery
    cinder-home/dist/stable/cinder-signature.sh
    cinder-home/dist/stable/cinder-chain.sh
    cinder-home/dist/stable/libcinder_mono.so
    cinder-home/dist/stable/cinder-hagowrap
    cinder-home/dist/stable/cinder-guard.sh
    cinder-home/dist/stable/cinder-preload.sh
    cinder-home/dist/stable/cinder-fastboot.sh
    cinder-home/dist/stable/cinder-bootimg
    cinder-home/dist/stable/cinder-kernel.sh
    cinder-home/dist/stable/cinder-kernel
    cinder-home/dist/stable/libcinder_aac.so
    cinder-home/dist/stable/libfdk-aac-enc.so
    cinder-home/dist/stable/libcinder_atrac.so
    cinder-home/dist/stable/libcinder_fmrec.so
    cinder-home/dist/stable/libcinder_btwatch.so
    cinder-home/dist/stable/cinder-wifi
    cinder-home/dist/stable/cinder_a30fm.ko
    cinder-home/dist/stable/wifi-compat.ko
    cinder-home/dist/stable/wifi-cfg80211.ko
    cinder-home/dist/stable/wifi-mtk_wmt_wifi_soc.ko
    cinder-home/dist/stable/wifi-wlan_mt.ko
    cinder-home/dist/stable/wifi-wpa_supplicant
    cinder-home/dist/stable/wifi-wpa_cli
    cinder-home/dist/stable/wifi-iw
    cinder-home/dist/stable/wifi-curl
    cinder-home/dist/stable/wifi-cacert.pem
    cinder-home/dist/stable/wifi-shairport-sync
    cinder-home/dist/stable/wifi-openssl
    cinder-home/dist/stable/wifi-shairport-sync-ap2
    cinder-home/dist/stable/wifi-nqptp
    cinder-home/dist/stable/wifi-libfdk-aac-dec.so
    cinder-home/dist/stable/wifi-wifi-up.sh
    cinder-home/dist/stable/wifi-wifi-down.sh
    cinder-home/dist/stable/wifi-dhcp.sh
    cinder-home/dist/stable/wifi-cinder_radio.txt
    cinder-home/dist/stable/cinder_components.conf
    cinder-home/dist/stable/cinder_home_install.upg
    cinder-home/dist/stable/cinder_home_uninstall.upg
    cinder-home/dist/stable/cinder_home_install.nw-wm1a.upg
    cinder-home/dist/stable/cinder_home_uninstall.nw-wm1a.upg
    cinder-home/dist/stable/cinder_survey.upg
    cinder-home/dist/stable/cinder_survey.nw-wm1a.upg
)
# The parts (deploy/parts.list: languages' words and fonts) and the list itself.
PAYLOAD_FILES+=(cinder-home/dist/stable/cinder-parts.list)
while read -r f _; do
    case "$f" in ''|'#'*) ;; *) PAYLOAD_FILES+=("cinder-home/dist/stable/cinder-part-$f") ;; esac
done < cinder-home/deploy/parts.list
# The developer payload: the same files under dist/dev, plus the probe, which only it has.
STABLE_COUNT=${#PAYLOAD_FILES[@]}
for f in "${PAYLOAD_FILES[@]:0:$STABLE_COUNT}"; do
    PAYLOAD_FILES+=("${f/dist\/stable\//dist/dev/}")
done
PAYLOAD_FILES+=(cinder-home/dist/dev/cinder-probe)
MISSING=0
for f in "${PAYLOAD_FILES[@]}"; do
    [ -f "$f" ] || { echo "    missing: $f"; MISSING=1; }
done
[ "$MISSING" = 0 ] || die "payload incomplete — the installer would not build"
ok "all payload files present"

# ── 5. write the payload MANIFEST, so the runner can check what this script checked ─────────
#
# THE HOLE THIS CLOSES (docs/SHORTCOMINGS.md item 4, D4). Everything above is real verification and
# none of it is REQUIRED: `git tag v1.2.3 && git push --tags` triggers release.yml directly, and
# that workflow only checks the payload files EXIST. So the one guard standing between a stale
# dist/ and a published installer full of last week's binaries was a script you had to remember to
# use. "The release integrity guard is real, correct, and opt-in."
#
# The runner cannot re-run the check itself — the byte-for-byte comparison needs the glibc-2.23
# cross toolchain, which is the whole reason the payload is built here in the first place. So instead this
# records WHAT WAS VERIFIED, and the runner checks the record still describes the tree:
#
#   * the sha256 of every payload file, so a payload edited after verification fails;
#   * the TAG it was verified for, so a later `git tag` that skipped this script finds a manifest
#     naming the previous version and fails.
#
# NO COMMIT LINE. It used to record `commit $(git rev-parse HEAD)`, and that could never converge:
# the manifest is written BEFORE the commit that contains it, so run 1 recorded the parent, you
# committed, and run 2 recomputed the line against the new HEAD — a fresh diff, another demand to
# commit, for ever. v0.1.6 sat in that loop. The hashes are the provenance that matters; the commit
# is `git log -1 -- cinder-home/dist/PAYLOAD.sha256` for anyone who wants it, and unlike a
# self-referential field it is actually true.
#
# On its own it closes the ACCIDENT (a forgotten step, a stale payload), which is the failure this
# project has actually had: anyone who can push can rewrite it. Its signature, made below, closes the
# other case. A player's Wi-Fi update takes a release only if the list is signed with the
# maintainer's key, which is on this computer and never on GitHub (tools/sign_release.sh).
MANIFEST=cinder-home/dist/PAYLOAD.sha256
{
    echo "# Cinder release payload manifest."
    echo "# Written by tools/release.sh AFTER a byte-for-byte rebuild check; verified by"
    echo "# .github/workflows/release.yml before anything is published. Do not edit by hand —"
    echo "# a mismatch here is the runner telling you the payload is not what was verified."
    echo "tag $TAG"
    sha256sum "${PAYLOAD_FILES[@]}"
} > "$MANIFEST.tmp"
if cmp -s "$MANIFEST.tmp" "$MANIFEST"; then
    rm -f "$MANIFEST.tmp"
    ok "payload manifest current for $TAG"
elif [ -n "$DRY" ]; then
    rm -f "$MANIFEST.tmp"
    act "payload manifest written for $TAG  [would]"
    CHANGED+=("payload manifest")
else
    mv "$MANIFEST.tmp" "$MANIFEST"
    act "payload manifest written for $TAG"
    CHANGED+=("payload manifest")
fi

# Signed here, where the key is; it asks for the key's password. The second run finds it signed.
if [ -n "$DRY" ]; then
    bash tools/sign_release.sh check >/dev/null 2>&1 || CHANGED+=("signature")
elif ! bash tools/sign_release.sh check >/dev/null 2>&1; then
    bash tools/sign_release.sh sign || die "the payload list is not signed, so no player would take this update over Wi-Fi"
    CHANGED+=("signature")
fi

# ── 6. the installer itself must build and pass its tests ──────────────────────────────────
note "building + testing the installer locally …"
( cd installer && cargo test --quiet && cargo build --release --quiet ) \
    || die "installer build/test failed — fix before tagging"
ok "installer builds and tests pass"

# ── 7. stop and hand the diff over, or tag ─────────────────────────────────────────────────
if [ -n "$DRY" ]; then
    if [ ${#CHANGED[@]} -gt 0 ]; then
        printf '\n\033[1;33m--dry-run: preparing %s would change: %s.\033[0m\n' \
               "$TAG" "$(joined "${CHANGED[@]}")"
        printf 'Nothing was edited and nothing was tagged. Re-run without --dry-run to do it.\n\n'
    else
        printf '\n\033[1;33m--dry-run: everything is already prepared for %s. ' "$TAG"
        printf 'Nothing was tagged.\033[0m\n\n'
    fi
    exit 0
fi

# The installer's pictures are drawn by Windows and never come out byte-identical twice (3c), so on
# a run where they are the ONLY change, the committed ones are put back instead of asking for
# another commit. Without this every run re-rendered them, asked for a commit, and never reached
# the tag (v0.3.17-rc2: two "prepare" commits and no tag).
# Names may hold a hyphen (installer-options-library.png): `[a-z]*` missed it and the loop came back
# (v0.3.20-rc1).
if [ "$(joined "${CHANGED[@]}")" = "installer screenshots" ] \
   && [ -z "$(git status --porcelain | grep -v ' docs/screenshots/installer-[a-z-]*\.png$')" ]; then
    git checkout -- docs/screenshots/installer-*.png
    CHANGED=()
    note "installer screenshots differ only in how Windows drew them this time — kept the committed ones"
fi

# A tag points at a commit, so anything uncommitted is simply not in the release. This is the ONE
# place that check belongs — after every change this script makes, so it is asked once and answered
# with a single commit, rather than three times with three.
if [ -n "$(git status --porcelain)" ]; then
    printf '\n'
    if [ ${#CHANGED[@]} -gt 0 ]; then
        ok "prepared $TAG: $(joined "${CHANGED[@]}")"
    else
        note "the tree was already dirty before this run — nothing here changed it"
    fi
    printf '\n\033[1mReview, then commit — everything %s needs is in this one diff:\033[0m\n\n' "$TAG"
    git status --short | sed 's/^/    /'
    printf '\n    git add -A && git commit -m "release: prepare %s"\n' "$TAG"
    printf '    tools/release.sh %s\n\n' "$TAG"
    [ -n "$DIRTY_AT_START" ] && printf '  (the tree already had uncommitted work when this started — check the list above\n   is only what you meant to ship.)\n\n'
    exit 0
fi
ok "working tree clean — everything for $TAG is committed"

# ── 8. tag and push ────────────────────────────────────────────────────────────────────────
if [ -n "$STALE_TAG" ]; then
    git tag -d "$TAG" >/dev/null
    note "removed the unpushed $TAG left by an earlier run"
fi
# No upload: pushing the tag starts release.yml, which builds the payload itself (payload.yml) and
# ships it only if every file matches the manifest committed above — this machine's build.

git tag -a "$TAG" -m "Cinder $TAG"
ok "tagged $TAG"
git push origin "$TAG" \
    || die "the push was refused, so $TAG exists only here — fix what it says, commit, and run tools/release.sh $TAG again (the tag is re-made)"
ok "pushed $TAG"

REPO="$(git remote get-url origin | sed -e 's#.*github.com[:/]##' -e 's#\.git$##')"
printf '\nGitHub is now building the installers. Watch it:\n'
printf '    https://github.com/%s/actions\n' "$REPO"
printf 'The release appears at:\n'
printf '    https://github.com/%s/releases/tag/%s\n\n' "$REPO" "$TAG"
