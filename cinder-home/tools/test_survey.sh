#!/usr/bin/env bash
# Sandbox test for deploy/survey.sh, the read-only collector the installer's "Survey this player"
# runs in Sony's updater. It builds a small fake player (a /system, a /proc, a /contents), runs the
# script against it, and checks the three things that matter:
#   1. it READS: nothing under the fake /system or /proc changes (a hash of the tree is compared);
#   2. it SCRUBS: a serial, a MAC and a Bluetooth name planted in the fake player are not in the output;
#   3. it REPORTS: facts.txt carries the model and firmware facts the fit report reads, and
#      /contents holds the status line and the archive. Full mode copies libraries, normal mode never does.
set -u
SP="$(mktemp -d /tmp/cinder_survey_test.XXXXXX)"
trap 'rm -rf "$SP"' EXIT
HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="$HERE/../deploy/survey.sh"
PASS=0; FAIL=0
check() { if [ "$2" = "$3" ]; then printf '  ok    %-56s -> %s\n' "$1" "$2"; PASS=$((PASS+1))
  else printf '  FAIL  %-56s -> %s (want %s)\n' "$1" "$2" "$3"; FAIL=$((FAIL+1)); fi; }

# A "busybox" that is just the host's tools: `busybox awk ...` -> `awk ...`.
printf '#!/bin/sh\nexec "$@"\n' > "$SP/busybox"; chmod +x "$SP/busybox"

mkplayer() {  # mkplayer <root> <walkmanone:0|1>
    local R="$1"
    mkdir -p "$R/system/vendor/sony/lib" "$R/system/vendor/sony/bin" "$R/system/etc" "$R/proc" "$R/contents"
    printf 'ro.board.platform=mt8590\nro.product.model=NW-A36\nro.model.number=NW-A30\nro.build.version.sdk=19\nro.serialno=0123456789ABCDEF\nbt.addr=11:22:33:44:55:66\n' > "$R/system/build.prop"
    printf 'Hardware\t: MT8590\nprocessor\t: 0\nprocessor\t: 1\nSerial\t\t: 5e71a1deadbeef\n' > "$R/proc/cpuinfo"
    printf 'MemTotal:        1017692 kB\n' > "$R/proc/meminfo"
    printf 'Linux version 3.10.26 (build@host) gcc\n' > "$R/proc/version"
    printf 'major minor #blocks name\n 179 8 32768 mmcblk0p8\n' > "$R/proc/partitions"
    printf 'rootfs / rootfs rw 0 0\n' > "$R/proc/mounts"
    printf 'console=ttyMT1 mac=AA:BB:CC:DD:EE:FF\n' > "$R/proc/cmdline"
    mkdir -p "$R/sys/block/mmcblk0/mmcblk0p8"; echo 32768 > "$R/sys/block/mmcblk0/mmcblk0p8/size"
    mkdir -p "$R/sys/module/icx_pm_helper/parameters"; echo 2 > "$R/sys/module/icx_pm_helper/parameters/icx_bid2"
    echo "elf" > "$R/system/vendor/sony/lib/libSoundServiceFw.so"
    echo "elf" > "$R/system/vendor/sony/lib/libicudata.so.61"
    echo "elf" > "$R/system/vendor/sony/bin/HgrmMediaPlayerApp"
    printf 'pcm.!default { type hw card 0 }\n# my headphones: ssid=HomeWifi\nprocessIds=keepme\n' > "$R/system/etc/asound.conf"
    [ "$2" = 1 ] && mkdir -p "$R/system/etc/.mod"
    true
}
tree_hash() { (cd "$1" && find system proc -type f -print0 | sort -z | xargs -0 sha256sum; find system proc | sort) | sha256sum; }
run() {  # run <root>
    SURVEY_SYS="$1/system" SURVEY_CONTENTS="$1/contents" SURVEY_PROC="$1/proc" SURVEY_SYSFS="$1/sys" \
    SURVEY_WORK="$1/work" SURVEY_NOMOUNT=1 SURVEY_BB="$SP/busybox" sh "$SRC" >"$1/out.txt" 2>&1
}

echo "-- a Walkman One player, normal mode"
R="$SP/a"; mkplayer "$R" 1
before="$(tree_hash "$R")"
run "$R"
after="$(tree_hash "$R")"
check "the fake /system and /proc are unchanged" "$after" "$before"
check "the status line says done" "$(cut -c1-14 "$R/contents/cinder-survey.txt")" "survey 1: done"
mkdir "$R/x" && tar -xf "$R/contents/cinder-survey.tar" -C "$R/x"
F="$R/x/survey/facts.txt"
check "facts: SoC from cpuinfo" "$(grep '^cpu_hardware=' "$F")" "cpu_hardware=MT8590"
check "facts: the board's own number" "$(grep '^board_id=' "$F")" "board_id=2"
check "facts: board platform" "$(grep '^board_platform=' "$F")" "board_platform=mt8590"
check "facts: model" "$(grep '^product_model=' "$F")" "product_model=NW-A36"
check "facts: Walkman One marker" "$(grep '^firmware=' "$F")" "firmware=walkmanone"
check "facts: libicudata" "$(grep '^libicudata=' "$F")" "libicudata=libicudata.so.61"
check "facts: SoundServiceFw present" "$(grep '^lib_libSoundServiceFw=' "$F")" "lib_libSoundServiceFw=present"
check "facts: the survey says it finished" "$(grep '^done=' "$F")" "done=yes"
check "facts: boot partition size" "$(grep '^boot_p8_sectors=' "$F")" "boot_p8_sectors=32768"
check "facts: not full" "$(grep '^full=' "$F")" "full=no"
check "hashes list the player app" "$(grep -c 'HgrmMediaPlayerApp$' "$R/x/survey/hashes/files.txt")" "1"
check "no Sony library was copied" "$(ls "$R/x/survey/libs" 2>/dev/null | wc -l)" "0"
leaks="$(grep -rEl '0123456789ABCDEF|11:22:33:44:55:66|AA:BB:CC:DD:EE:FF|HomeWifi|5e71a1deadbeef' "$R/x" | wc -l)"
check "serial, MACs and the SSID are not in the output" "$leaks" "0"

check "a word that only contains ssid is left alone" "$(grep -c keepme "$R/x/survey/configs/asound.conf")" "1"

echo "-- a stock player, full mode"
R="$SP/b"; mkplayer "$R" 0
touch "$R/contents/cinder-survey-full"
run "$R"
mkdir "$R/x" && tar -xf "$R/contents/cinder-survey.tar" -C "$R/x"
check "facts: stock marker" "$(grep '^firmware=' "$R/x/survey/facts.txt")" "firmware=stock"
check "facts: full" "$(grep '^full=' "$R/x/survey/facts.txt")" "full=yes"
check "the allow-listed library was copied" "$(ls "$R/x/survey/libs")" "libSoundServiceFw.so"

echo "-- a player with a missing /system"
R="$SP/c"; mkdir -p "$R/contents" "$R/proc" "$R/system"
run "$R"
check "still finishes with a status line" "$(cut -c1-9 "$R/contents/cinder-survey.txt")" "survey 1:"

[ -n "${KEEP_TAR:-}" ] && cp "$SP/a/contents/cinder-survey.tar" "$KEEP_TAR"
echo; echo "passed $PASS, failed $FAIL"
[ "$FAIL" = 0 ]
