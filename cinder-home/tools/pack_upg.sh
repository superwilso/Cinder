#!/usr/bin/env bash
# pack_upg.sh — reproducibly build the cinder-home install/uninstall .UPG payloads and
# refresh the pushable binary into cinder-home/dist/.  No device, no sudo.
#
# A NWZ .UPG built for exec_file delivery is just two files packed with the model KAS:
#   file[0] = exec_file.sh  (Rockbox bootstrap: clears the fw-upgrade flag — brick-safe —
#             then extracts file[1] to /tmp/exec and runs it as root in the updater)
#   file[1] = our payload    (install_cinderhome.sh / uninstall_cinderhome.sh)
# The cinder-home BINARY is NOT in the .UPG — it's pushed separately to /contents/cinder-home
# (tools/flash.sh --push) and the installer copies it into /system. So a code change only
# needs the binary refreshed; the .UPG only changes when a deploy script changes.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CH="$HERE/.."                                  # cinder-home/
REPO="$CH/.."
UPGTOOL="$REPO/artifacts/upgtool"
EXECFILE="$REPO/artifacts/repos/rockbox/utils/nwztools/scripts/exec_file.sh"
# WHICH KEY THE PACKAGE IS SEALED WITH. A .UPG is encrypted with the model's KAS, and Sony's
# updater silently refuses one it cannot decrypt: it boots, fails, and reboots, leaving no log and
# no change — which looks exactly like "the installer did nothing".
#
# That is not hypothetical. A player running Walkman One has had its NVP rewritten: on the A55 here
# on 2026-09-21, `nvpstr kas` returned e8d171a5…26c — the **nw-wm1a** KAS — so every nw-a50 package
# was rejected without a word. Pack a second one for that key and it installs normally.
#
#   pack_upg.sh dev                  the A50 package (default)
#   pack_upg.sh dev nw-wm1a          for a player whose KAS says WM1A (Walkman One)
#
# Read a player's own key with `nvpstr kas` over adb, or `upgtool -m ?` to see which model it is.
MODEL="${2:-nw-a50}"
# WALKMAN ONE'S UPDATER WANTS ITS OWN PASSKEY, NOT JUST THE nw-wm1a KAS. Measured 2026-10-30 on a
# Walkman One A55 (#41): a plain nw-wm1a package was refused at "CHECK MD5 & SIGNATURE" (fur EUPG),
# and the same payload sealed with Walkman One's AES passkey/IV (`upgtool -w`, the seal its own
# tunings and Wampy's W1 build use) ran to COMPLETE. The running system's /bin/fwpchk takes the
# plain one and refuses -w, so test a W1 package through the updater, never with fwpchk alone.
# Rockbox's upgtool has no -w; nw-installer's build of it does (a build tool only, nothing shipped).
SEAL=("$REPO/artifacts/upgtool")
if [ "$MODEL" = nw-wm1a ]; then
    SEAL=("$REPO/artifacts/repos/nw-installer/tools/upgtool/upgtools/upgtool" -w)
    [ -x "${SEAL[0]}" ] || { echo "ERR: the Walkman One package needs nw-installer's upgtool (-w) at ${SEAL[0]}"; exit 1; }
fi
# Channel: stable (default) | dev. Artifacts go to dist/<channel>/ so the two builds never clobber.
# The install/uninstall .UPGs are channel-agnostic (they push whatever binary is at /contents/
# cinder-home); only the staged binary differs (dev = "CINDER DEV" marker + self-enables adb).
CHANNEL="${1:-stable}"
case "$CHANNEL" in stable|dev) ;; *) echo "usage: pack_upg.sh [stable|dev] [model]"; exit 1 ;; esac
# -n is upgtool's no-colour flag (without it the names arrive wrapped in escape codes), and the
# list goes to STDERR, so it has to be folded in. The list is captured FIRST rather than piped
# straight into grep: `upgtool -m ?` has nothing to do and exits non-zero, and under `pipefail`
# that fails the whole pipeline even when grep matched — which refused every model, including the
# default one.
MODEL_LIST="$("$UPGTOOL" -n -m '?' 2>&1 || true)"
case "$MODEL_LIST" in
    *"  $MODEL: kas="*) ;;
    *) echo "ERR: upgtool does not know a model called '$MODEL' (upgtool -n -m '?' lists them)"; exit 1 ;;
esac
DIST="$CH/dist/$CHANNEL"
[ "${CINDER_APP:-}" = 4 ] && DIST="$CH/dist/v4-$CHANNEL"   # build.sh's folder for v0.4
mkdir -p "$DIST"
echo "[pack_upg] channel: $CHANNEL -> $DIST"

[ -x "$UPGTOOL" ] || { echo "ERR: upgtool not built at $UPGTOOL (run: make phase1)"; exit 1; }
[ -f "$EXECFILE" ] || { echo "ERR: exec_file.sh template missing at $EXECFILE"; exit 1; }

pack() {  # pack <payload.sh> <out.upg>
    local payload="$1" out="$2" tmp; tmp="$(mktemp -d)"
    cp "$EXECFILE" "$tmp/exec_file.sh"
    cp "$payload"  "$tmp/payload.sh"
    # create: `upgtool -c <OUTPUT.UPG> <file0> <file1>` — first positional is the OUTPUT file,
    # then the two members in index order (0 = exec_file bootstrap, 1 = payload). (-o is for
    # extract only; create needs ≥2 input files or it dereferences files[1] and crashes.)
    "${SEAL[@]}" -m "$MODEL" --create "$tmp/fw.UPG" "$tmp/exec_file.sh" "$tmp/payload.sh" >/dev/null
    [ -f "$tmp/fw.UPG" ] || { echo "ERR: upgtool produced no .UPG for $payload"; ls -la "$tmp"; exit 1; }
    cp "$tmp/fw.UPG" "$out"
    # round-trip verify: extract (-n no-color) and confirm both members come back intact
    "${SEAL[@]}" -n -e -m "$MODEL" -o "$tmp/rt" "$out" >/dev/null 2>&1 || true
    { [ -f "$tmp/rt0.bin" ] && [ -f "$tmp/rt1.bin" ]; } \
        || { echo "ERR: round-trip verify failed for $out"; ls -la "$tmp"; exit 1; }
    # extracted members are block-padded; compare only the original payload length
    local plen; plen="$(stat -c%s "$tmp/payload.sh")"
    cmp -s -n "$plen" "$tmp/rt1.bin" "$tmp/payload.sh" \
        || { echo "ERR: round-trip payload mismatch for $out"; exit 1; }
    rm -rf "$tmp"
    echo "  packed $(basename "$out")  ($(stat -c%s "$out") bytes, round-trip OK)"
}

echo "[pack_upg] building install/uninstall/survey .UPG ($MODEL)…"
SUFFIX=""
[ "$MODEL" = nw-a50 ] || SUFFIX=".$MODEL"
pack "$CH/deploy/install_cinderhome.sh"   "$DIST/cinder_home_install$SUFFIX.upg"
pack "$CH/deploy/uninstall_cinderhome.sh" "$DIST/cinder_home_uninstall$SUFFIX.upg"
# The read-only survey the installer's "Survey this player" stages (deploy/survey.sh). It changes
# nothing on the player; it is sealed per key like the others so the updater accepts it.
pack "$CH/deploy/survey.sh"              "$DIST/cinder_survey$SUFFIX.upg"

# The CHANNEL binaries are staged by `build.sh <channel>` into this same dist/<channel>/ dir, so we
# do NOT copy from cinder-home/cinder-home here (that's whatever was built LAST — would mismatch the
# channel). Just confirm the matching binary is present.
if [ -f "$DIST/cinder-home" ]; then
    echo "  $CHANNEL binary present: ${DIST#"$CH"/}/cinder-home ($(stat -c%s "$DIST/cinder-home") bytes)"
else
    echo "  WARN: ${DIST#"$CH"/}/cinder-home missing — run: bash build.sh $CHANNEL"
fi
echo "[pack_upg] dist ready:"; ls -la "$DIST"
