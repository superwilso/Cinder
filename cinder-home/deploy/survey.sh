#!/bin/sh
# survey.sh — exec_file payload; runs ONCE in the NWZ UPDATER as root (exec_file.sh has already
# cleared the fw-upgrade flag, so this is brick-safe). It READS a player and writes one file to the
# drive: /contents/cinder-survey.tar. The installer's "Survey this player" (--survey) stages it,
# fetches the result, scrubs and checks it, and the person attaches it to an issue. That is how a
# model Cinder does not run on yet can be worked on without the player on the maintainer's desk
# (docs/MAP_YOUR_PLAYER.md, issue #68).
#
# WHAT IT NEVER DOES: write to /system, /data or any partition; install, remove or change a file;
# read the owner's music or settings. It mounts /system READ-ONLY if nobody has, and unmounts only
# what it mounted. Its only writes are its scratch folder on the updater's ramdisk and the files
# below on /contents.
#
# WHAT IT CAN SEE: this is the updater, not the running player. /system is the player's (so
# firmware, libraries, properties, configs and their hashes are real); processes, sockets, ALSA
# and sysfs are the updater's and are NOT collected. Those need the live map
# (tools/device_map/device_map.py over adb), which a Walkman One player can give.
#
# OUTPUT (all on /contents):
#   cinder-survey.txt       one-line status, written first and last: the installer reads it to
#                           tell "the updater never ran this" from "it ran and failed"
#   cinder-survey.tar    survey/facts.txt (KEY=VALUE, what the fit report reads), survey.log,
#                           system/, hashes/, listings/, configs/ and, with the full marker, libs/
#
# FULL MODE: only when the installer staged /contents/cinder-survey-full (the person ticked it,
# having been told the Sony libraries go into a public issue). Without it nothing of Sony's is
# copied but text configs: libraries are listed and hashed, never copied.
#
# Same shape as install_cinderhome.sh: every file op through the updater's own busybox. The paths
# below are variables only so tools/test_survey.sh can run the script in a sandbox.
SYS="${SURVEY_SYS:-/system}"
CON="${SURVEY_CONTENTS:-/contents}"
PROCD="${SURVEY_PROC:-/proc}"
SYSFS="${SURVEY_SYSFS:-/sys}"
WORK="${SURVEY_WORK:-/tmp/cinder-survey}"
VERSION=1
STATUS="$CON/cinder-survey.txt"
OUTFILE="$CON/cinder-survey.tar"
FULL_MARK="$CON/cinder-survey-full"

BB="${SURVEY_BB:-/xbin/busybox}"
[ -x "$BB" ] || BB=/system/xbin/busybox
[ -x "$BB" ] || BB=busybox

"$BB" rm -f "$STATUS" "$OUTFILE" 2>/dev/null
echo "survey $VERSION: started" > "$STATUS" 2>/dev/null

"$BB" rm -rf "$WORK" 2>/dev/null
D="$WORK/survey"
"$BB" mkdir -p "$D/system" "$D/hashes" "$D/listings" "$D/configs" "$D/libs" || {
    echo "survey $VERSION: failed: no scratch space" > "$STATUS"; exit 0; }
LOG="$D/survey.log"
say() { echo "$*" >> "$LOG"; }
say "cinder survey script v$VERSION  $("$BB" date 2>/dev/null)"

# ── mounts: what was there before, and undo only ours ───────────────────────────────────────
SYSTEM_PREMOUNTED=0
"$BB" grep -q " $SYS " "$PROCD/mounts" 2>/dev/null && SYSTEM_PREMOUNTED=1
if [ "$SYSTEM_PREMOUNTED" = 0 ] && [ -z "$SURVEY_NOMOUNT" ]; then
    mount -t ext4 -o ro /emmc@android "$SYS" 2>/dev/null || say "mount: /system did not mount ro"
fi
cleanup() {
    [ "$SYSTEM_PREMOUNTED" = 0 ] && [ -z "$SURVEY_NOMOUNT" ] && umount "$SYS" 2>/dev/null
    true
}

# ── scrubbing ───────────────────────────────────────────────────────────────────────────────
# A MAC in any spelling, and the value of any property that names a person's device. The host
# checks again (installer/src/survey.rs): this is the first of two nets, not the only one.
scrub() {
    "$BB" sed -E \
        -e 's/([0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}/xx:xx:xx:xx:xx:xx/g' \
        -e '/([Ss]erial|SERIAL|[Ii]mei|IMEI|meid|MEID|bdaddr|btaddr|bt\.addr|[Pp]assword|PASSWORD|[Ss]ecret|SECRET|[Tt]oken|TOKEN|[Aa]ccount)/ s/(\]:|=) *\[?.*/\1 [scrubbed]/' \
        -e '/(^|[^A-Za-z])([Ss]sid|SSID)/ s/(\]:|=) *\[?.*/\1 [scrubbed]/' \
        -e 's/^([Ss]erial[[:space:]]*:).*/\1 [scrubbed]/'
}
# copy_text <src> <dest>: a small text file, scrubbed. Skipped when it is missing or large.
copy_text() {
    [ -f "$1" ] || return 0
    [ "$("$BB" wc -c < "$1" 2>/dev/null)" -le 262144 ] 2>/dev/null || { say "skipped (large): $1"; return 0; }
    scrub < "$1" > "$2" 2>/dev/null
}

# ── facts.txt: what the host-side fit report reads ───────────────────────────────────────────
F="$D/facts.txt"
fact() { echo "$1=$2" >> "$F"; }
prop() {  # prop <file> <name>
    "$BB" grep -m1 "^$2=" "$1" 2>/dev/null | "$BB" cut -d= -f2-
}
BP="$SYS/build.prop"

fact survey_version "$VERSION"
fact kernel "$("$BB" cat "$PROCD/version" 2>/dev/null | "$BB" head -1 | scrub)"
fact cpu_hardware "$("$BB" grep -m1 '^Hardware' "$PROCD/cpuinfo" 2>/dev/null | "$BB" cut -d: -f2- | "$BB" tr -d '\r' | "$BB" sed 's/^ *//')"
fact cpu_cores "$("$BB" grep -c '^processor' "$PROCD/cpuinfo" 2>/dev/null)"
fact ram_kb "$("$BB" awk '/^MemTotal/ {print $2; exit}' "$PROCD/meminfo" 2>/dev/null)"
fact board_platform "$(prop "$BP" ro.board.platform)"
fact product_model "$(prop "$BP" ro.product.model)"
fact product_name "$(prop "$BP" ro.product.name)"
fact model_number "$(prop "$BP" ro.model.number)"
fact product_board "$(prop "$BP" ro.product.board)"
fact board_id "$("$BB" cat "$SYSFS/module/icx_pm_helper/parameters/icx_bid2" 2>/dev/null)"
fact build_id "$(prop "$BP" ro.build.id)"
fact build_display "$(prop "$BP" ro.build.display.id)"
fact android_release "$(prop "$BP" ro.build.version.release)"
fact android_sdk "$(prop "$BP" ro.build.version.sdk)"

# Walkman One's marker, the same one install_cinderhome.sh reads.
FW=stock; [ -d "$SYS/etc/.mod" ] && FW=walkmanone
fact firmware "$FW"
[ -d "$SYS/vendor/unknown321" ] && fact wampy present || fact wampy absent
[ -d "$SYS/vendor/cinder" ] && fact cinder present || fact cinder absent

# The model key: a per-MODEL constant (it says which package Sony's updater accepts), not a
# per-device secret. Walkman One rewrites it, so it also says whose package this player takes.
KAS=""
if command -v nvpstr >/dev/null 2>&1; then KAS="$(nvpstr kas 2>/dev/null | "$BB" tr -cd 'A-Za-z0-9')"; fi
fact kas "$KAS"

# Partition layout and the sizes that matter to the `kernel` component (boot is found by size).
"$BB" cat "$PROCD/partitions" > "$D/system/partitions.txt" 2>/dev/null
"$BB" cat "$PROCD/mounts" 2>/dev/null | scrub > "$D/system/mounts.txt"
"$BB" cat "$PROCD/cmdline" 2>/dev/null | "$BB" tr ' ' '\n' | scrub > "$D/system/cmdline.txt"
"$BB" cat "$PROCD/cpuinfo" 2>/dev/null | scrub > "$D/system/cpuinfo.txt"
"$BB" cat "$PROCD/meminfo" 2>/dev/null > "$D/system/meminfo.txt"
[ -r "$PROCD/config.gz" ] && "$BB" cat "$PROCD/config.gz" > "$D/system/kernel_config.gz" 2>/dev/null
for p in "$SYSFS"/block/mmcblk0/mmcblk0p*; do
    [ -r "$p/size" ] && echo "$("$BB" basename "$p") $("$BB" cat "$p/size" 2>/dev/null)" >> "$D/system/partition_sectors.txt"
done
# cinder-kernel.sh finds the boot partition by exactly this size (32768 sectors, mmcblk0p8).
fact boot_p8_sectors "$("$BB" cat "$SYSFS/block/mmcblk0/mmcblk0p8/size" 2>/dev/null)"
fact contents_free_kb "$("$BB" df -k "$CON" 2>/dev/null | "$BB" awk 'NR>1 {print $4; exit}')"
fact system_free_kb "$("$BB" df -k "$SYS" 2>/dev/null | "$BB" awk 'NR>1 {print $4; exit}')"

# ── what the player's /system is made of ────────────────────────────────────────────────────
for f in build.prop default.prop; do copy_text "$SYS/$f" "$D/system/$f"; done
for dir in vendor/sony/bin vendor/sony/lib vendor/sony/plugins lib bin xbin vendor/lib \
           vendor/cinder vendor/cinder/bin vendor/unknown321 vendor/unknown321/bin etc etc/.mod; do
    [ -d "$SYS/$dir" ] || continue
    name="$(echo "$dir" | "$BB" tr '/' '_')"
    "$BB" ls -l "$SYS/$dir" 2>/dev/null | scrub > "$D/listings/$name.txt"
done

# SHA-256 of every file Cinder, Wampy or Walkman One patch, preload, replace or link against.
# A hash says "this exact Sony build", which is what decides whether a binary patch lines up.
HASHER=sha256sum; "$BB" sha256sum /dev/null >/dev/null 2>&1 || HASHER=md5sum
fact hash_algo "$HASHER"
for dir in vendor/sony/bin vendor/sony/lib vendor/sony/plugins/platforms lib vendor/unknown321/lib; do
    [ -d "$SYS/$dir" ] || continue
    for f in "$SYS/$dir"/*; do
        [ -f "$f" ] && [ ! -L "$f" ] || continue
        "$BB" "$HASHER" "$f" 2>/dev/null
    done
done > "$D/hashes/files.txt"
fact hashed_files "$("$BB" wc -l < "$D/hashes/files.txt" 2>/dev/null)"
fact sha_HgrmMediaPlayerApp "$("$BB" grep '/vendor/sony/bin/HgrmMediaPlayerApp$' "$D/hashes/files.txt" 2>/dev/null | "$BB" awk '{print $1; exit}')"
fact libicudata "$("$BB" ls "$SYS/vendor/sony/lib" 2>/dev/null | "$BB" grep -m1 '^libicudata\.so\.[0-9]')"
fact sony_service_libs "$("$BB" ls "$SYS/vendor/sony/lib" 2>/dev/null | "$BB" grep -c 'Service')"
for l in libSoundServiceFw libBtTransmitterService libUsbDeviceAudioPlayerService \
         libAudioAnalyzerService libTunerPlayerService libaudiohal-uacalsasingletrack \
         libaudiohal-adleralsa libaudiohal-dualtrackmixalsa libaudiohal-a2dpsnksingletrack; do
    [ -f "$SYS/vendor/sony/lib/$l.so" ] && fact "lib_$l" present || fact "lib_$l" absent
done
fact asound_conf "$([ -f "$SYS/etc/asound.conf" ] && echo present || echo absent)"

# ── text configs: the player's own, scrubbed ────────────────────────────────────────────────
copy_text "$SYS/etc/asound.conf" "$D/configs/asound.conf"
for f in "$SYS"/etc/*.conf "$SYS"/etc/*.xml "$SYS"/etc/*.cfg "$SYS"/vendor/sony/etc/*; do
    [ -f "$f" ] || continue
    copy_text "$f" "$D/configs/$("$BB" basename "$f")"
done
for f in "$SYS"/vendor/sony/bin/*.appcfg "$SYS"/vendor/sony/bin/*.rc "$SYS"/etc/init*.rc; do
    [ -f "$f" ] && copy_text "$f" "$D/configs/$("$BB" basename "$f")"
done

# ── full mode: the audio, Bluetooth and USB libraries themselves ─────────────────────────────
if [ -f "$FULL_MARK" ]; then
    fact full yes
    for l in libSoundServiceFw libBtTransmitterService libUsbDeviceAudioPlayerService \
             libAudioAnalyzerService libaudiohal-uacalsasingletrack libaudiohal-adleralsa \
             libaudiohal-dualtrackmixalsa libaudiohal-a2dpsnksingletrack libUsbMgrServiceFw; do
        [ -f "$SYS/vendor/sony/lib/$l.so" ] && "$BB" cp "$SYS/vendor/sony/lib/$l.so" "$D/libs/" 2>/dev/null
    done
else
    fact full no
    "$BB" rmdir "$D/libs" 2>/dev/null
fi
cleanup

# ── pack it ─────────────────────────────────────────────────────────────────────────────────
# A plain tar, not tar.gz: the installer is dependency-free (no gzip reader), and it reads this
# archive itself to run its own leak check before the person is asked to attach it anywhere.
fact "done" yes
if "$BB" tar -C "$WORK" -cf "$OUTFILE" survey 2>/dev/null && [ -s "$OUTFILE" ]; then
    echo "survey $VERSION: done $("$BB" wc -c < "$OUTFILE" 2>/dev/null) bytes" > "$STATUS"
else
    "$BB" rm -f "$OUTFILE"
    echo "survey $VERSION: failed: could not pack" > "$STATUS"
fi
"$BB" rm -rf "$WORK" 2>/dev/null
sync
exit 0
