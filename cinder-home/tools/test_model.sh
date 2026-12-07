#!/usr/bin/env bash
# Host test for install_cinderhome.sh's WHICH PLAYER check (the `model-block` fence).
#
# Walkman One gives the A30, A40 and A50 the same package key, so this property is what keeps an
# A50-only part (the kernel, llusbdac) off an A30 and refuses the rest. The lines below are copied
# from real files: stock A50 1.02's /system/build.prop and the NW-A36 survey (#68).
set -u
SP="$(mktemp -d /tmp/cinder_model_test.XXXXXX)"
trap 'rm -rf "$SP"' EXIT
PASS=0; FAIL=0
check() { if [ "$2" = "$3" ]; then printf '  ok    %-40s -> %s\n' "$1" "$2"; PASS=$((PASS+1))
  else printf '  FAIL  %-40s -> %s (want %s)\n' "$1" "$2" "$3"; FAIL=$((FAIL+1)); fi; }

printf '#!/bin/sh\nexec "$@"\n' > "$SP/busybox"; chmod +x "$SP/busybox"
awk '$0 ~ "^# <<< model-block" {f=0} f; $0 ~ "^# >>> model-block" {f=1}' \
    "$(dirname "$0")/../deploy/install_cinderhome.sh" | sed "s|/system/build.prop|$SP/build.prop|" > "$SP/block.sh"
grep -q 'MODEL=a30' "$SP/block.sh" || { echo "FAIL: model-block not found"; exit 1; }

model() {  # model <build.prop text> -> the MODEL the block sets
    printf '%s' "$1" > "$SP/build.prop"
    BB="$SP/busybox" sh -c ". '$SP/block.sh'; echo \$MODEL"
}

check "stock A50 1.02"            "$(model $'ro.product.board=BBDMP5_linux\nro.model.number=NW-A50Series\n')" a50
check "NW-A36 on Walkman One"     "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-A30Series\n')" a30
check "an A40"                    "$(model $'ro.model.number=NW-A40Series\n')" other
check "no ro.model.number"        "$(model $'ro.product.board=BBDMP5_linux\n')" a50
check "CRLF line ending"          "$(model $'ro.model.number=NW-A30Series\r\n')" a30
rm -f "$SP/build.prop"
check "no build.prop at all"      "$(BB="$SP/busybox" sh -c ". '$SP/block.sh'; echo \$MODEL")" a50

echo "test_model: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
