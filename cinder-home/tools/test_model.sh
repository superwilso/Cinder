#!/usr/bin/env bash
# Host test for install_cinderhome.sh's WHICH PLAYER check (the `model-block` fence).
#
# Walkman One gives the A30, A40 and A50 the same package key, so this property is what keeps an
# A50-only part (the kernel, llusbdac) off an A30 and refuses the rest. The A50 and A36 lines below
# are copied from real files: stock A50 1.02's /system/build.prop and the NW-A36 survey (#68). The
# Walkman One ZX300 line is what a 64 GB ZX300 read on 2026-12-28; the stock one is put together from
# musicOS's notes on the ZX300A. Also runs the `zx300-options` fence, which decides what a ZX300 leaves out.
set -u
SP="$(mktemp -d /tmp/cinder_model_test.XXXXXX)"
trap 'rm -rf "$SP"' EXIT
PASS=0; FAIL=0
check() { if [ "$2" = "$3" ]; then printf '  ok    %-40s -> %s\n' "$1" "$2"; PASS=$((PASS+1))
  else printf '  FAIL  %-40s -> %s (want %s)\n' "$1" "$2" "$3"; FAIL=$((FAIL+1)); fi; }

printf '#!/bin/sh\nexec "$@"\n' > "$SP/busybox"; chmod +x "$SP/busybox"
INSTALLER="$(dirname "$0")/../deploy/install_cinderhome.sh"
block() { awk -v n="$1" '$0 ~ "^# <<< " n {f=0} f; $0 ~ "^# >>> " n {f=1}' "$INSTALLER"; }
block model-block | sed "s|/system/build.prop|$SP/build.prop|; s|/sys/module/[a-z_/0-9]*|$SP/bid|" > "$SP/block.sh"
grep -q 'MODEL=a30' "$SP/block.sh" || { echo "FAIL: model-block not found"; exit 1; }
block zx300-options > "$SP/options.sh"
grep -q 'WANT_VOLTABLE=region' "$SP/options.sh" || { echo "FAIL: zx300-options not found"; exit 1; }

model() {  # model <build.prop text> [board number] -> the MODEL the block sets
    printf '%s' "$1" > "$SP/build.prop"
    rm -f "$SP/bid"; [ -n "${2:-}" ] && echo "$2" > "$SP/bid"
    BB="$SP/busybox" sh -c ". '$SP/block.sh'; echo \$MODEL"
}

check "stock A50 1.02"            "$(model $'ro.product.board=BBDMP5_linux\nro.model.number=NW-A50Series\n')" a50
check "NW-A36 on Walkman One"     "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-A30Series\n')" a30
check "an A40"                    "$(model $'ro.model.number=NW-A40Series\n')" other
check "A50 on Walkman One"        "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-A50Series\n')" a50
check "no ro.model.number"        "$(model $'ro.product.board=BBDMP5_linux\n')" other
check "an A50 name, no board"     "$(model $'ro.model.number=NW-A50Series\n')" other
check "an A50 name, unknown board" "$(model $'ro.product.board=BBDMP4_linux\nro.model.number=NW-A50Series\n')" other
check "an empty build.prop"       "$(model '')" other
check "CRLF line ending"          "$(model $'ro.model.number=NW-A30Series\r\n')" a30
check "stock ZX300"               "$(model $'ro.product.board=BBDMP3_linux\nro.model.number=NW-ZX300Series\n')" zx300
check "a ZX300 on Walkman One"    "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-ZX300Series\n')" zx300
check "a ZX300 name on an A50's board" "$(model $'ro.product.board=BBDMP5_linux\nro.model.number=NW-ZX300Series\n')" other
check "a ZX300 name, no board"    "$(model $'ro.model.number=NW-ZX300Series\n')" other
check "an A50 name on a ZX300's board" "$(model $'ro.product.board=BBDMP3_linux\nro.model.number=NW-A50Series\n')" other
check "no number on a ZX300's board" "$(model $'ro.product.board=BBDMP3_linux\n')" other
check "no number on Walkman One's board" "$(model $'ro.product.board=BBDMP2_linux\n')" other
check "a WM1A"                    "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-WM1A\n')" other
A50=$'ro.product.board=BBDMP5_linux\nro.model.number=NW-A50Series\n'
check "an A50, board number 0"    "$(model "$A50" 0)" a50
check "an A50, number not found (-1)" "$(model "$A50" -1)" a50
check "A50 firmware on an A40's board" "$(model "$A50" 2)" other
check "A50 firmware on a ZX300's board" "$(model "$A50" 1)" other
check "an A30, board number 0"    "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-A30Series\n' 0)" a30
check "a ZX300, board number 1"   "$(model $'ro.product.board=BBDMP2_linux\nro.model.number=NW-ZX300Series\n' 1)" zx300
rm -f "$SP/build.prop" "$SP/bid"
check "no build.prop at all"      "$(BB="$SP/busybox" sh -c ". '$SP/block.sh'; echo \$MODEL")" other

# Every option the installer reads, all ticked, as an options file on the drive could have them.
OPTS="$(sed -n 's/^WANT_\([A-Z_]*\)="$(comp_bool .*/\1/p' "$INSTALLER")"
options() {  # options <MODEL> -> the options still on, the volume table, the signature and the chain
    { echo "MODEL=$1; WANT_VOLTABLE=stock; WANT_SIGNATURE=pv1; WANT_CHAIN=clearbass"; for o in $OPTS; do echo "WANT_$o=1"; done; cat "$SP/options.sh"
      echo 'echo "table=$WANT_VOLTABLE sig=$WANT_SIGNATURE chain=$WANT_CHAIN"'; for o in $OPTS; do echo "[ \"\$WANT_$o\" = 1 ] && echo $o"; done; } > "$SP/run.sh"
    sh "$SP/run.sh" | grep -v '^components: ' | sort | tr '\n' ' '
}
check "a ZX300 with every option ticked" "$(options zx300)" \
    "AUDIOBOOKS BATTERY CLOCK MSC POWER PREVIEW SCROBBLE SEARCH UMOUNT table=region sig=stock chain=default "
check "an A50 keeps every option" "$(options a50)" "$(printf '%s\n' $OPTS 'table=stock sig=pv1 chain=clearbass' | sort | tr '\n' ' ')"

echo "test_model: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
