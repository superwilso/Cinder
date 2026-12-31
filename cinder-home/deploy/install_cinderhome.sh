#!/bin/sh
# install_cinderhome.sh — exec_file payload; runs ONCE in the NWZ UPDATER as root
# (exec_file.sh already cleared the fup flag, so this is brick-safe). It installs the
# cinder-home easel Home app and makes appmgr launch it INSTEAD of the stock Qt
# HgrmMediaPlayerApp — the true Option-B replacement (no SIGSTOP overlay, no blit war).
#
# MECHANISM (least-invasive): the 9 MB Qt binary is left 100% untouched. We only swap the
# 78-byte HgrmMediaPlayerApp.appcfg so appmgr's `command:` points at a tiny launcher, which
# execs cinder-home. cinder-home registers with appmgr under the name "HgrmMediaPlayerApp"
# and completes the Foreground handshake via easel::ApplicationBase::run() — so appmgr is
# satisfied and does NOT reboot (see analysis/F_appmgr_home/RE_findings.md).
#
# UPDATER TOOLING (hardened 2026-07-01 after a false-abort on the first flash): the NWZ
#   updater's AMBIENT shell utilities are unreliable — a bare `wc -c` returned 0 (→ the
#   size-sanity check false-aborted a GOOD copy) and `rm -f` choked on its own flag. Wampy
#   avoids this by invoking `/xbin/busybox <cmd>` for every op; we now do the same, so the
#   brick-critical .appcfg write no longer rides on those flaky tools. A runtime fallback
#   (/xbin/busybox → /system/xbin/busybox → bare) covers layout variance. mount/umount/sync
#   stay ambient — exec_file.sh already proved the updater's own mount works (it remounts
#   /contents rw and our log lands there).
#
# SAFETY — BAD-BOOT COUNTER + AUTO-REVERT (hardened 2026-06-26 after a hung launch needed wbrt):
#   The launcher increments /data/cinder/bootcount each boot; the counter is reset to 0
#   ONLY by cinder-home once it proves HEALTHY (painted + survived 8 s). So a crash OR
#   HANG never resets it -> it accumulates and after MAXBAD=4 boots the launcher execs the stock
#   Qt app -> stock UI returns on its own, NO PC/wbrt. (The old blind 60s-timer reset is removed:
#   a hung process "survived" it -> the counter never accumulated -> soft-brick.) Manual escapes:
#   a USB cable connected at boot -> stock (needs no filesystem at all), or /contents/cinderhome_off
#   over USB-MSC. State lives on /data (ext4) because /contents is vfat AND is unmounted for
#   USB-MSC -> when it went missing the counter stopped advancing and the device could not revert.
#   All writes here are ATOMIC (temp+verify+mv) + a FINAL SANITY GATE reverts to stock if any
#   piece is wrong, so a partial install can't soft-brick. Full revert: cinder_home_uninstall.upg.
# The original Qt binary is never modified; only the .appcfg (backed up to .appcfg.real).
LOG=/contents/cinder_home_install.log
exec >>"$LOG" 2>&1
echo "================================================================"
echo "== cinder-home installer  $(date 2>/dev/null)"

# ── busybox anchor ─────────────────────────────────────────────────────────────────────────
# Route every file op through the updater's known-good busybox (see UPDATER TOOLING above).
BB=/xbin/busybox
[ -x "$BB" ] || BB=/system/xbin/busybox
[ -x "$BB" ] || BB=busybox      # last resort: whatever is on PATH (may be the flaky one)
echo "busybox: $BB ($("$BB" 2>&1 | head -1 2>/dev/null))"

VENDOR=/system/vendor/cinder
BIN=$VENDOR/bin
SRC=/contents/cinder-home
SRC_UMOUNT=/contents/cinder-umount
SRC_POWER=/contents/cinder-power
SRC_MSC=/contents/cinder-msc
SRC_CLOCK=/contents/cinder-clock
SRC_FM=/contents/cinder-fm
SRC_VOLTABLE=/contents/cinder-voltable
SRC_BATTERY=/contents/cinder-battery
SRC_SIGNATURE=/contents/cinder-signature.sh
SRC_CHAIN=/contents/cinder-chain.sh
SRC_MONO=/contents/libcinder_mono.so
SRC_HAGOWRAP=/contents/cinder-hagowrap
SRC_GUARD=/contents/cinder-guard.sh
SRC_PRELOAD=/contents/cinder-preload.sh
SRC_FASTBOOT=/contents/cinder-fastboot.sh
SRC_KERNEL_SH=/contents/cinder-kernel.sh
SRC_BOOTIMG=/contents/cinder-bootimg
SRC_KERNEL=/contents/cinder-kernel
SRC_BTAAC=/contents/libcinder_aac.so
SRC_ATRAC=/contents/libcinder_atrac.so
SRC_FMREC=/contents/libcinder_fmrec.so
SRC_BTWATCH=/contents/libcinder_btwatch.so
SRC_FDK=/contents/libfdk-aac-enc.so
SONYBIN=/system/vendor/sony/bin
APPCFG=$SONYBIN/HgrmMediaPlayerApp.appcfg
LAUNCH=$BIN/cinderhome-launch.sh

# ── optional components ────────────────────────────────────────────────────────────────────
# Which optional parts to install, chosen on the host by tools/configure.sh and staged next to
# the binaries. See deploy/components.conf for the catalogue and what each one costs.
#
# This file is READ, never SOURCED. /contents is vfat and is writable by anyone who plugs the
# player in over USB-MSC, so `. $COMPONENTS` would execute whatever a user (or anything that had
# access to the device) left in it, as root, in the updater. We grep out one KEY=VALUE at a time
# and whitelist-validate every value before it is used.
#
# A MISSING file is not an error — it means "defaults", which reproduces the behaviour this
# installer had before components existed, so older staging layouts keep working unchanged.
COMPONENTS=/contents/cinder_components.conf

comp_raw() {  # comp_raw <VARNAME> — echo the last assignment, or empty
    [ -f "$COMPONENTS" ] || return 0
    "$BB" grep -E "^$1=[A-Za-z0-9_]*[[:space:]]*$" "$COMPONENTS" 2>/dev/null \
        | "$BB" tail -1 | "$BB" cut -d= -f2 | "$BB" tr -cd 'A-Za-z0-9_'
}
comp_bool() {  # comp_bool <VARNAME> <default> — only ever echoes 0 or 1
    v="$(comp_raw "$1")"
    case "$v" in 0|1) echo "$v" ;; *) echo "$2" ;; esac
}
comp_voltable() {  # comp_voltable — only ever echoes a known table keyword
    v="$(comp_raw CINDER_VOLTABLE)"
    case "$v" in stock|wm1a|w1|region) echo "$v" ;; *) echo stock ;; esac
}
comp_chain() { # comp_chain — only ever echoes a known chain name
    v="$(comp_raw CINDER_CHAIN)"
    case "$v" in default|clearbass) echo "$v" ;; *) echo default ;; esac
}
comp_sig() {   # comp_sig — only ever echoes a known variant name
    v="$(comp_raw CINDER_SIGNATURE)"
    case "$v" in stock|pv1|pv2|clock|hw1|hw2) echo "$v" ;; *) echo stock ;; esac
}

WANT_POWER="$(comp_bool CINDER_POWER 1)"
WANT_MSC="$(comp_bool CINDER_MSC 1)"
WANT_CLOCK="$(comp_bool CINDER_CLOCK 1)"
WANT_UMOUNT="$(comp_bool CINDER_UMOUNT 1)"
WANT_FM="$(comp_bool CINDER_FM 1)"
WANT_BATTERY="$(comp_bool CINDER_BATTERY 1)"
WANT_SEARCH="$(comp_bool CINDER_SEARCH 0)"
WANT_AUDIOBOOKS="$(comp_bool CINDER_AUDIOBOOKS 0)"
WANT_PREVIEW="$(comp_bool CINDER_PREVIEW 0)"
WANT_SCROBBLE="$(comp_bool CINDER_SCROBBLE 1)"
WANT_PRELOAD="$(comp_bool CINDER_PRELOAD 0)"
WANT_BT_AAC="$(comp_bool CINDER_BT_AAC 0)"
WANT_ATRAC="$(comp_bool CINDER_ATRAC 0)"
WANT_FMREC="$(comp_bool CINDER_FMREC 0)"
WANT_LLUSBDAC="$(comp_bool CINDER_LLUSBDAC 0)"
WANT_BT_SBC_XQ="$(comp_bool CINDER_BT_SBC_XQ 0)"
WANT_WIFI="$(comp_bool CINDER_WIFI 0)"
WANT_FAST_BOOT="$(comp_bool CINDER_FAST_BOOT 0)"
WANT_KERNEL="$(comp_bool CINDER_KERNEL 0)"
WANT_VOLTABLE="$(comp_voltable)"
WANT_SIGNATURE="$(comp_sig)"
WANT_CHAIN="$(comp_chain)"

if [ -f "$COMPONENTS" ]; then
    echo "components: from $COMPONENTS"
else
    echo "components: no $COMPONENTS staged — using defaults"
fi
echo "components: chain=$WANT_CHAIN power=$WANT_POWER msc=$WANT_MSC clock=$WANT_CLOCK umount=$WANT_UMOUNT fm=$WANT_FM voltable=$WANT_VOLTABLE battery=$WANT_BATTERY search=$WANT_SEARCH scrobble=$WANT_SCROBBLE preload=$WANT_PRELOAD bt-aac=$WANT_BT_AAC bt-sbc-xq=$WANT_BT_SBC_XQ signature=$WANT_SIGNATURE atrac=$WANT_ATRAC fmrec=$WANT_FMREC llusbdac=$WANT_LLUSBDAC wifi=$WANT_WIFI fast-boot=$WANT_FAST_BOOT kernel=$WANT_KERNEL"


# ── what was ALREADY mounted before we touched anything ──────────────────────────────────────
# This script is written for the updater, where /system and /data are ours to mount and ours to
# take away again. Run on a LIVE system it is a guest: both are already mounted, and unmounting
# them pulls the floor out from under a RUNNING player. Observed 2026-09-21 — a live install's
# tail `umount /data` SUCCEEDED and left the player with no /data at all until
# `/system/bin/mount_partition usrdata` put it back. (It can succeed even though the script also
# "mounted" /data: mounting the same filesystem on the same point again STACKS a second mount that
# shadows the first, so one umount pops a layer and a second install pops the real one.)
#
# So: record the state we found, and at the end undo only what we did. /proc is the right test
# here even though the updater need not have it — when /proc is missing the greps fail, both flags
# stay 0, and we get exactly the updater behaviour this script has always had. Failing that way
# round is the safe one: unmounting a ramdisk mount costs nothing, unmounting a live player's
# /data costs the player.
# >>> mount-block — tools/test_install_mounts.sh and test_cable_pass.sh run these lines as they are
SYSTEM_PREMOUNTED=0
SYSTEM_PREMOUNT_RO=0
DATA_PREMOUNTED=0
if "$BB" grep -q " /system " /proc/mounts 2>/dev/null; then
    SYSTEM_PREMOUNTED=1
    # Sony mounts /system ro at normal boot; Walkman One mounts it rw and puts it back to ro at the
    # end of its own boot script. Either way, leaving a live player's /system writable is not ours
    # to decide, so remember which it was and restore it.
    case ",$("$BB" awk '$2 == "/system" { print $4; exit }' /proc/mounts 2>/dev/null)," in
        *,ro,*) SYSTEM_PREMOUNT_RO=1 ;;
    esac
fi
"$BB" grep -q " /data " /proc/mounts 2>/dev/null && DATA_PREMOUNTED=1

# Undo our own mounts, and nothing else. Every early-exit path below calls this instead of
# unmounting blind.
cleanup_mounts() {
    if [ "$DATA_PREMOUNTED" = 1 ]; then
        :   # someone else's mount — a running system's, most likely. Leave it alone.
    else
        umount /data 2>/dev/null
    fi
    if [ "$SYSTEM_PREMOUNTED" = 1 ]; then
        if [ "$SYSTEM_PREMOUNT_RO" = 1 ]; then
            # EXPECTED TO FAIL ON A LIVE INSTALL, and it must say so rather than swallow it.
            # Replacing the running Home app's own binary unlinks the inode it still has mapped
            # (`/system/.../cinder-home (deleted)` in its /proc/PID/maps), which is an ext4 orphan,
            # and remount,ro is EBUSY until that reference goes — measured 2026-09-22, with BOTH
            # `mount -o remount,ro /system` and the device+mountpoint form. The next boot mounts
            # /system ro on its own, so this is a note, not a fault.
            if mount -o remount,ro /emmc@android /system 2>/dev/null; then
                echo "mounts: /system restored to ro"
            else
                echo "mounts: /system left rw — remount,ro is busy (the old binary is still mapped"
                echo "        by the running Home app). The next boot mounts it ro again."
            fi
        fi
    else
        umount /system 2>/dev/null
    fi
    true
}

mount -t ext4 -o rw /emmc@android /system 2>/dev/null
mount -o remount,rw /emmc@android /system 2>/dev/null

# ── WHICH FIRMWARE IS UNDERNEATH ─────────────────────────────────────────────────────────────
# Cinder now installs onto two bases: Sony's stock 1.02 and MrWalkman's Walkman One (verified on
# W1 3.02, 2026-09-21/22). They behave differently in ways that have each already cost a session,
# and until now the install log could not tell them apart — a W1 install read exactly like a stock
# one, so every symptom was diagnosed against the wrong base.
#
# The marker is `/system/etc/.mod`, the tree Walkman One's boot script re-applies on every boot
# (analysis/RE_walkmanone_extract.md). It is NOT `/sbin/boot_complete.sh` + `/opt2`, which this
# used until 2026-11-02: Sony's own 1.02 ramdisk ships a 111-byte boot_complete.sh (`sleep 45`,
# then `setprop boot.complete 1`; Walkman One's is 43,869 bytes) and /opt2 is a stock partition,
# so every stock player read as Walkman One. And in the updater /sbin is the updater's ramdisk, not
# the player's: this runs here, after /system is mounted above, so the answer is the player's.
FIRMWARE=stock
if [ -d /system/etc/.mod ]; then
    FIRMWARE=walkmanone
fi
echo "firmware: $FIRMWARE"
if [ "$FIRMWARE" = walkmanone ]; then
    echo "firmware: Walkman One detected (/system/etc/.mod)"
    # Three things a W1 player's install log should carry, because each one has been mistaken for
    # a Cinder fault before:
    #   1. A .UPG for this player must be sealed nw-wm1a, not nw-a50. W1 rewrites the model
    #      identity, so `nvpstr kas` answers with the NW-WM1A key and Sony's updater drops an
    #      nw-a50 package SILENTLY (`nvp zr 26 4` = EUPG). tools/pack_upg.sh dev nw-wm1a builds it.
    #      This direct install is unaffected — it never goes through the updater.
    echo "firmware: packages for this player must be sealed nw-wm1a (pack_upg.sh <channel> nw-wm1a)"
    #   2. adb does not survive a W1 boot unless W1 is told to keep it, and without adb the next
    #      failure is undiagnosable. The key is read outside W1's TMD5 guard, so it works even in
    #      the "no tuning applied" state.
    if [ -f /contents/CFW/settings.txt ] \
       && "$BB" grep -q '^ADB=1' /contents/CFW/settings.txt 2>/dev/null; then
        echo "firmware: ADB=1 is set in /contents/CFW/settings.txt — adb survives reboots"
    else
        echo "firmware: NOTE add a line ADB=1 to /contents/CFW/settings.txt to keep adb across boots"
    fi
    #   3. W1 ships a MOCK libTunerPlayerService.so (79,916 B vs stock's 96,308 B) because the
    #      WM1Z identity it adopts has no tuner. The chip is still physically there and answering,
    #      and Cinder drives it through /proc/regmon/Si4708icx rather than that library — measured
    #      2026-09-22: tune, a graded RSSI meter and hardware seek all work, stereo lock at 100.0
    #      MHz. So FM is supported here; it is Sony's own FM UI that is missing, not the hardware.
    if [ "$WANT_FM" = 1 ]; then
        echo "firmware: FM on Walkman One uses Cinder's own register path (W1's tuner service is a stub)"
    fi
fi

# ── the state partition: mounted by US, not by the updater ───────────────────────────────────
# The NWZ updater boots from a small ramdisk and provides only /contents (exec_file.sh remounts
# it rw); everything else a payload needs, it mounts itself — which is why /system is mounted
# above. /data is the same deal: at normal boot it is `usrdata /emmc@usrdata /data ext4` (see
# WHERE THE STATE LIVES, in the launcher below), but nothing here ever mounted it. Until 0.3.8
# every /data write in this script therefore landed on the updater's RAMDISK — or failed — and
# evaporated at reboot, with 2>/dev/null hiding it (issue #14): the post-install cable pass
# never reached the launcher, the first boot after an install still had the cable in (the
# installer says DO NOT UNPLUG), rung 0's cable escape sent it to Sony's player, and a good
# install looked exactly like a failed one that "reverted". With /data actually mounted, the
# cable pass, the bad-boot flag clears, search/scrobble flags and the mono counter all survive
# the reboot they are written for.
#
# Two things the read-back below cannot see, because a write to an UNMOUNTED /data reads back
# "1" perfectly well — which is exactly how this went unnoticed until 0.3.8:
#   * the updater's /dev need not carry Sony's /emmc@* aliases, so the mount is retried against
#     the raw partition (usrdata = mmcblk0p28 — see RECOVERY.md's partition table);
#   * /proc need not be mounted in the updater, so the mounts table is not trusted on its own.
#     A sentinel dropped on the RAMDISK settles it instead: a real mount hides the file, a
#     failed one leaves it in plain sight. /proc is the fallback for when the sentinel itself
#     cannot be written (a read-only ramdisk), not the other way round.
#
# THE SENTINEL CARRIES THIS RUN'S TOKEN, AND IS ONLY DROPPED WHEN /data IS NOT ALREADY MOUNTED.
# It used to be an empty `touch`, dropped unconditionally. On a live system that `touch` lands on
# the REAL /data, nothing removed it (the cleanup below only ran on a failed mount), and the next
# UPDATER install then found "the sentinel" in plain sight after a good mount, decided /data was
# not mounted, and skipped the cable pass — issue #14's symptom, reintroduced by its own fix. A
# 0-byte stray from exactly that was on the A55 on 2026-09-23 (/data/.cinder_premount, from the
# 2026-09-22 20:33 live install). Matching the token means an old stray can never be mistaken for
# this run's marker, and the unconditional removal below clears any that exist.
[ -d /data ] || "$BB" mkdir -p /data 2>/dev/null
SENTINEL=0
SENTINEL_TOKEN="cinder-premount $$"
if [ "$DATA_PREMOUNTED" != 1 ]; then
    echo "$SENTINEL_TOKEN" > /data/.cinder_premount 2>/dev/null \
        && [ "$("$BB" cat /data/.cinder_premount 2>/dev/null)" = "$SENTINEL_TOKEN" ] && SENTINEL=1
fi
data_is_mounted() {
    if [ "$SENTINEL" = 1 ]; then
        [ "$("$BB" cat /data/.cinder_premount 2>/dev/null)" = "$SENTINEL_TOKEN" ] && return 1
        return 0
    fi
    "$BB" grep -q " /data " /proc/mounts 2>/dev/null
}
# A live player mounts /data itself, with options this script has no business changing:
# `rw,nodev,noexec,noatime,discard` at normal boot. A blind `mount -o remount,rw` here replaced
# those with the kernel's defaults (measured 2026-09-22: `rw,relatime,discard` — nodev and noexec
# both GONE) and nothing put them back until the next reboot. So when /proc already says /data is
# there, mount nothing: it is mounted, and it is not ours.
if [ "$DATA_PREMOUNTED" = 1 ]; then
    echo "state: /data was already mounted — leaving its mount options alone"
else
    mount -t ext4 -o rw /emmc@usrdata /data 2>/dev/null
    mount -o remount,rw /emmc@usrdata /data 2>/dev/null
    data_is_mounted || mount -t ext4 -o rw /dev/block/mmcblk0p28 /data 2>/dev/null
fi
DATA_MOUNTED=0
# If /proc said /data was mounted before we started, that IS the answer and the sentinel cannot
# improve on it. The sentinel test is built for the updater, where /data starts unmounted; on a
# live system `touch /data/.cinder_premount` succeeds on the REAL /data, so SENTINEL=1, and whether
# the file is then visible depends on whether our own mount happened to stack over and shadow it.
# That is why the same script reported "not mounted" in one live session (→ the cable pass was
# silently not written, and the first boot landed on Sony's player) and "mounted" in the next.
if [ "$DATA_PREMOUNTED" = 1 ]; then
    DATA_MOUNTED=1
else
    data_is_mounted && DATA_MOUNTED=1
fi
# ALWAYS remove it. A failed mount leaves our sentinel on the ramdisk; a good one hides it (gone at
# reboot anyway), and then this removes only a stray left on the real partition by an older build.
"$BB" rm -f /data/.cinder_premount 2>/dev/null
if [ "$DATA_MOUNTED" = 1 ]; then
    echo "state: /data (/emmc@usrdata) mounted"
else
    # Fails toward stock: every /data write below degrades to a no-op, exactly as it did before
    # this mount existed — but said out loud in the log instead of being silently swallowed.
    echo "WARN: /emmc@usrdata could not be mounted at /data — the cable pass and the flag"
    echo "      clears will not survive the reboot; a boot with the USB cable in will show the"
    echo "      stock player. Unplug the cable and restart the player to reach Cinder."
fi
# <<< mount-block

# ── WHICH PLAYER ─────────────────────────────────────────────────────────────────────────────
# Walkman One answers every A30, A40 and A50 with the same package key, so Sony's updater accepts
# this package on all of them; this is the first point that can tell them apart. Walkman One leaves
# `ro.model.number` as the player's own: NW-A50Series on an A55, NW-A30Series on an A36 (the first
# A30 survey, #68). The A30 runs Cinder for testing without the two parts built for the A50's board:
# the `kernel` option (its I2C layout differs: the codec sits on bus 2) and `llusbdac` (made for
# the A50's USB setup). Anything else is refused before a single write. An A50 is the model number
# NW-A50Series on BBDMP5 (stock) or BBDMP2 (Walkman One, analysis/RE_walkmanone_extract.md); both
# have to be read and agree, so an unread or contradictory player gets nothing built for the A50.
#
# THE ZX300, for testing. MEASURED 2026-12-28 on one 64 GB ZX300 with Walkman One: model number
# `NW-ZX300Series`, board BBDMP2, a kernel configured for BBDMP3. A stock ZX300 has not been read;
# BBDMP3 is what musicOS's notes give for the ZX300A. Walkman One puts BBDMP2 on other models too (the
# A36 above), so the board can rule a player out and cannot name one: both have to agree here.
# >>> model-block — cinder-home/tools/test_model.sh runs these lines as they are
MODEL_NUMBER="$("$BB" sed -n 's/^ro\.model\.number=//p' /system/build.prop 2>/dev/null | "$BB" head -1 | "$BB" tr -cd 'A-Za-z0-9-')"
BOARD="$("$BB" sed -n 's/^ro\.product\.board=//p' /system/build.prop 2>/dev/null | "$BB" head -1 | "$BB" tr -cd 'A-Za-z0-9_')"
case "$MODEL_NUMBER:$BOARD" in
    NW-ZX300Series:BBDMP3_linux|NW-ZX300Series:BBDMP2_linux) MODEL=zx300 ;;
    *:BBDMP3_linux) MODEL=other ;;
    NW-A50Series:BBDMP5_linux|NW-A50Series:BBDMP2_linux) MODEL=a50 ;;
    NW-A30Series:*) MODEL=a30 ;;
    *) MODEL=other ;;
esac
# The board's own number, which Sony's kernel reads from the circuit board at boot (its updater's too),
# so other firmware cannot change it: an A40 can run a port of the A50's. 0 on an A50 (measured) and an
# A30; 1 a ZX300, 2 an A40, 4 a WM1 by Sony's kernel source. Only a number that says "not an A50" counts:
# one that is not there (-1 or no file) leaves the names above to decide.
BOARD_ID="$("$BB" cat /sys/module/icx_pm_helper/parameters/icx_bid2 2>/dev/null)"
case "$MODEL:$BOARD_ID" in
    a50:|a50:0|a50:-1) ;;
    a50:*) MODEL=other ;;
esac
# <<< model-block
echo "model: $MODEL (${MODEL_NUMBER:-ro.model.number not read}, board ${BOARD:-not read}, board number ${BOARD_ID:-not read})"
if [ "$MODEL" = other ]; then
    echo "ERROR: this is an ${MODEL_NUMBER:-unknown model} (board ${BOARD:-not read}, number ${BOARD_ID:-not read}). Cinder installs on the NW-A50 series, and on"
    echo "       the NW-A30 series and the NW-ZX300 for testing; nothing on this player was changed."
    sync; cleanup_mounts
    echo "== install ABORTED (player model not supported yet); nothing changed. =="
    exit 0
fi
if [ "$MODEL" = a30 ]; then
    [ "$WANT_KERNEL" = 1 ] && echo "components: kernel is built for the NW-A50's board — skipped on this NW-A30"
    [ "$WANT_LLUSBDAC" = 1 ] && echo "components: llusbdac is built for the NW-A50's USB setup — skipped on this NW-A30"
    WANT_KERNEL=0
    WANT_LLUSBDAC=0
fi
# The ZX300 starts with the least that can run: whatever the options file says, nothing built for
# the A50's board or kernel, nothing that goes into Sony's services or its boot script, and no radio
# (it has no FM tuner). The volume table stays the one the player's own boot script loads, because
# Cinder's tables are for the A50. An option comes back here once it has run on a ZX300. The rest are
# let through though none has run there either: clock (the standard RTC node), battery detail (reads
# the charger, never writes it), and search, audiobooks, previews and scrobbling (Cinder's own files).
# >>> zx300-options — cinder-home/tools/test_model.sh runs these lines as they are
if [ "$MODEL" = zx300 ]; then
    on=0
    for c in KERNEL FM FMREC PRELOAD ATRAC BT_AAC BT_SBC_XQ WIFI FAST_BOOT LLUSBDAC; do
        eval "on=\$WANT_$c"
        [ "$on" = 1 ] && echo "components: $c has not been made for the ZX300 yet — skipped"
        eval "WANT_$c=0"
    done
    [ "$WANT_VOLTABLE" = region ] || echo "components: volume table '$WANT_VOLTABLE' is not for the ZX300 — keeping the player's own"
    [ "$WANT_SIGNATURE:$WANT_CHAIN" = stock:default ] || echo "components: sound signature and chain are not for the ZX300 — left as found"
    WANT_VOLTABLE=region; WANT_SIGNATURE=stock; WANT_CHAIN=default
fi
# <<< zx300-options

# the staged binary must be present (user copies 'cinder-home' to the storage root first)
if [ ! -f "$SRC" ]; then
    echo "ERROR: $SRC not found — copy the 'cinder-home' binary to the storage root"
    echo "       (tools/flash.sh --push cinder-home/cinder-home) before flashing. ABORT (no changes)."
    sync; cleanup_mounts; exit 0
fi
if [ ! -f "$APPCFG" ]; then
    echo "ERROR: $APPCFG not found — wrong device/layout. ABORT (no changes)."
    sync; cleanup_mounts; exit 0
fi

# Cinder's own folder (Wampy's /system/vendor/unknown321 until 2026-10-24; step 4b moves an old
# install out of it). 755 on both levels, explicitly: this runs with umask 077, so mkdir -p makes
# them 0700 and appmgr (uid 100) could not exec the launcher — no Home app at all.
"$BB" mkdir -p "$BIN" 2>/dev/null
"$BB" chmod 755 "$VENDOR" "$BIN" 2>/dev/null

# whole SRC COPY: the copy is there and is SRC, byte for byte. A full /system leaves a file cut
# short, which is not empty, and a cut-short helper would go in setuid root.
whole() { [ -s "$2" ] && "$BB" cmp -s "$1" "$2"; }

# 1) install the cinder-home binary ATOMICALLY (write temp -> verify -> mv). A truncated binary
#    must never become the live one. (busybox cp is flaky -> use cat>.)
"$BB" cat "$SRC" > "$BIN/cinder-home.tmp" 2>/dev/null
if [ ! -s "$BIN/cinder-home.tmp" ]; then
    echo "ERROR: failed to stage $BIN/cinder-home (copy failed/zero bytes). ABORT (no .appcfg change)."
    "$BB" rm -f "$BIN/cinder-home.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
# size sanity: the binary is ~2.6 MB. Measure with busybox (the ambient wc returned 0 and
# false-aborted the first flash). Compare against the SOURCE size too. Only abort on a
# *measured* implausibly-small file; if size is genuinely unmeasurable, the -s check above
# already proved the file is non-empty, so proceed and let the bad-boot counter be the net.
sz=$("$BB" wc -c < "$BIN/cinder-home.tmp" 2>/dev/null | "$BB" tr -cd '0-9')
srcsz=$("$BB" wc -c < "$SRC" 2>/dev/null | "$BB" tr -cd '0-9')
case "$sz"    in ''|*[!0-9]*) sz=-1;;    esac
case "$srcsz" in ''|*[!0-9]*) srcsz=-1;; esac
echo "staged size: $sz bytes (source $srcsz bytes)"
if [ "$sz" -ge 0 ] && [ "$sz" -lt 1000000 ]; then
    echo "ERROR: staged binary only $sz bytes (expected ~2.6MB) — partial copy. ABORT (no .appcfg change)."
    "$BB" rm -f "$BIN/cinder-home.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
if [ "$sz" -ge 0 ] && [ "$srcsz" -ge 0 ] && [ "$sz" != "$srcsz" ]; then
    echo "ERROR: staged $sz != source $srcsz bytes — truncated copy. ABORT (no .appcfg change)."
    "$BB" rm -f "$BIN/cinder-home.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
[ "$sz" -lt 0 ] && echo "WARN: size unmeasurable even via busybox; file is non-empty (-s passed) — proceeding; bad-boot counter is the net."
if ! whole "$SRC" "$BIN/cinder-home.tmp"; then
    echo "ERROR: the staged binary is not the one on the drive. ABORT (no .appcfg change)."
    "$BB" rm -f "$BIN/cinder-home.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
"$BB" chmod 0755 "$BIN/cinder-home.tmp"
"$BB" mv -f "$BIN/cinder-home.tmp" "$BIN/cinder-home"
echo "installed binary: $BIN/cinder-home ($sz bytes)"

# 1b) install the setuid-root umount helper (SETUID is what lets capless uid-100 cinder-home
#     unmount /contents for USB-MSC). Atomic temp->verify->chown root->chmod 4755->mv. Non-fatal:
#     if the helper is missing/bad, cinder falls back to the (racy) stock-trigger MSC path.
if [ "$WANT_UMOUNT" != 1 ]; then
    echo "components: umount NOT selected — skipping cinder-umount."
    "$BB" rm -f "$BIN/cinder-umount" 2>/dev/null
elif [ -s "$SRC_UMOUNT" ]; then
    "$BB" cat "$SRC_UMOUNT" > "$BIN/cinder-umount.tmp" 2>/dev/null
    if whole "$SRC_UMOUNT" "$BIN/cinder-umount.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-umount.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-umount.tmp"
        "$BB" mv -f "$BIN/cinder-umount.tmp" "$BIN/cinder-umount"
        echo "installed setuid helper: $BIN/cinder-umount ($("$BB" wc -c < "$BIN/cinder-umount" 2>/dev/null | "$BB" tr -cd '0-9') bytes, mode $("$BB" stat -c %a "$BIN/cinder-umount" 2>/dev/null))"
    else
        echo "WARN: cinder-umount stage empty or cut short — MSC will use the fallback path."
        "$BB" rm -f "$BIN/cinder-umount.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_UMOUNT not staged (tools/flash.sh --push dist/<ch>/cinder-umount) — MSC fallback path."
fi

# 1c) cinder-gpunode (the GPU present path's setuid helper) was deleted on 2026-10-05. Take an old
#     install's copy off the player: it chmods four kernel graphics nodes 0666 and nothing uses it.
"$BB" rm -f "$BIN/cinder-gpunode" 2>/dev/null

# 1d) install the setuid-root power helper (reboot(2) for Settings ▸ Power off / Restart, and for
#     the Power-button hold menu). Sony's PowerMgrServiceClient cannot serve those while Cinder is
#     the Home app — its shutdown barrier waits on an ACK we do not send. Same atomic
#     temp->chown root->chmod 4755->mv treatment. Non-fatal: without it Power off and Restart log
#     a clear failure and do nothing, which is what they effectively did before this existed.
if [ "$WANT_POWER" != 1 ]; then
    echo "components: power NOT selected — skipping cinder-power (no Power off / Restart)."
    "$BB" rm -f "$BIN/cinder-power" 2>/dev/null
elif [ -s "$SRC_POWER" ]; then
    "$BB" cat "$SRC_POWER" > "$BIN/cinder-power.tmp" 2>/dev/null
    if whole "$SRC_POWER" "$BIN/cinder-power.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-power.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-power.tmp"
        "$BB" mv -f "$BIN/cinder-power.tmp" "$BIN/cinder-power"
        echo "installed setuid helper: $BIN/cinder-power ($("$BB" wc -c < "$BIN/cinder-power" 2>/dev/null | "$BB" tr -cd '0-9') bytes, mode $("$BB" stat -c %a "$BIN/cinder-power" 2>/dev/null))"
    else
        echo "WARN: cinder-power stage empty or cut short — Power off / Restart will not work."
        "$BB" rm -f "$BIN/cinder-power.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_POWER not staged (tools/flash.sh --push dist/<ch>/cinder-power) — Power off / Restart will not work."
fi

# 1e) install the setuid-root USB-MSC helper. Both privileged steps of the handoff (binding the
#     LUN's backing block device, and switching sys.sony.config) are root-only, so without this
#     USB mass storage cannot work at all from capless cinder-home.
if [ "$WANT_MSC" != 1 ]; then
    echo "components: msc NOT selected — skipping cinder-msc (no USB mass storage)."
    "$BB" rm -f "$BIN/cinder-msc" 2>/dev/null
elif [ -s "$SRC_MSC" ]; then
    "$BB" cat "$SRC_MSC" > "$BIN/cinder-msc.tmp" 2>/dev/null
    if whole "$SRC_MSC" "$BIN/cinder-msc.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-msc.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-msc.tmp"
        "$BB" mv -f "$BIN/cinder-msc.tmp" "$BIN/cinder-msc"
        echo "installed setuid helper: $BIN/cinder-msc ($("$BB" wc -c < "$BIN/cinder-msc" 2>/dev/null | "$BB" tr -cd '0-9') bytes, mode $("$BB" stat -c %a "$BIN/cinder-msc" 2>/dev/null))"
    else
        echo "WARN: cinder-msc stage empty or cut short — USB mass storage will not work."
        "$BB" rm -f "$BIN/cinder-msc.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_MSC not staged (tools/flash.sh --push dist/<ch>/cinder-msc) — USB mass storage will not work."
fi

# 1f) install the setuid-root clock helper. settimeofday(2) and the RTC_SET_TIME ioctl both need
#     CAP_SYS_TIME, and cinder-home runs as uid 100 with an empty capability set. NOTHING in
#     vendor/sony/lib exposes a clock setter (a sweep of every library's demangled `virtual`
#     prototypes finds none), so the kernel is the only route. Same atomic
#     temp->chown root->chmod 4755->mv treatment. Non-fatal: without it the clock cannot be set.
if [ "$WANT_CLOCK" != 1 ]; then
    echo "components: clock NOT selected — skipping cinder-clock (clock cannot be set)."
    "$BB" rm -f "$BIN/cinder-clock" 2>/dev/null
elif [ -s "$SRC_CLOCK" ]; then
    "$BB" cat "$SRC_CLOCK" > "$BIN/cinder-clock.tmp" 2>/dev/null
    if whole "$SRC_CLOCK" "$BIN/cinder-clock.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-clock.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-clock.tmp"
        "$BB" mv -f "$BIN/cinder-clock.tmp" "$BIN/cinder-clock"
        echo "installed setuid helper: $BIN/cinder-clock ($("$BB" wc -c < "$BIN/cinder-clock" 2>/dev/null | "$BB" tr -cd '0-9') bytes, mode $("$BB" stat -c %a "$BIN/cinder-clock" 2>/dev/null))"
    else
        echo "WARN: cinder-clock stage empty or cut short — the clock cannot be set."
        "$BB" rm -f "$BIN/cinder-clock.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_CLOCK not staged (tools/flash.sh --push dist/<ch>/cinder-clock) — clock cannot be set."
fi

# 1f2) FM register helper. chmod 0666 on /proc/regmon/Si4708icx/{target,value} — the two kernel
#      files Sony's own driver publishes the FM tuner's registers through. Reaching them is what
#      gives the radio a real signal meter, a one-second band scan and the chip's hardware seek;
#      Sony's service has none of the three. Same atomic temp->chown root->chmod 4755->mv
#      treatment. Non-fatal: without it the radio still plays, scan falls back to measuring the
#      audio (about a minute) and the screen draws no meter rather than a fake one.
if [ "$WANT_FM" != 1 ]; then
    echo "components: fm NOT selected — skipping cinder-fm (no meter, slow scan)."
    "$BB" rm -f "$BIN/cinder-fm" 2>/dev/null
elif [ -s "$SRC_FM" ]; then
    "$BB" cat "$SRC_FM" > "$BIN/cinder-fm.tmp" 2>/dev/null
    if whole "$SRC_FM" "$BIN/cinder-fm.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-fm.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-fm.tmp"
        "$BB" mv -f "$BIN/cinder-fm.tmp" "$BIN/cinder-fm"
        echo "installed setuid helper: $BIN/cinder-fm ($("$BB" wc -c < "$BIN/cinder-fm" 2>/dev/null | "$BB" tr -cd '0-9') bytes, mode $("$BB" stat -c %a "$BIN/cinder-fm" 2>/dev/null))"
    else
        echo "WARN: cinder-fm stage empty or cut short — FM meter/fast scan unavailable."
        "$BB" rm -f "$BIN/cinder-fm.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_FM not staged (tools/flash.sh --push dist/<ch>/cinder-fm) — FM meter/fast scan unavailable."
fi

# 1f3) wired volume curve. Installs cinder-voltable (setuid-root) and records the chosen table in
#      /contents/cinder_voltable.conf, which the LAUNCHER applies on every boot — it has to be every
#      boot, because load_sony_driver re-installs the stock table each time. Putting the choice on
#      /contents means it can be changed over USB-MSC without a reinstall.
#      Non-fatal: without it the stock curve stays, which is what the device does today.
if [ -s "$SRC_VOLTABLE" ]; then
    "$BB" cat "$SRC_VOLTABLE" > "$BIN/cinder-voltable.tmp" 2>/dev/null
    if whole "$SRC_VOLTABLE" "$BIN/cinder-voltable.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-voltable.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-voltable.tmp"
        "$BB" mv -f "$BIN/cinder-voltable.tmp" "$BIN/cinder-voltable"
        echo "installed setuid helper: $BIN/cinder-voltable (mode $("$BB" stat -c %a "$BIN/cinder-voltable" 2>/dev/null))"
    else
        echo "WARN: cinder-voltable stage empty or cut short — the stock volume curve stays."
        "$BB" rm -f "$BIN/cinder-voltable.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_VOLTABLE not staged — the stock volume curve stays."
fi
# Only seed the conf if the user has not already got one: their on-device choice outranks the
# installer's default on a re-flash. One exception: choosing `region` (keep Sony's regional volume
# limit) always takes effect, so an install asked to keep the limit never leaves it lifted.
if [ ! -f /contents/cinder_voltable.conf ] || [ "$WANT_VOLTABLE" = region ]; then
    echo "$WANT_VOLTABLE" > /contents/cinder_voltable.conf 2>/dev/null
    echo "volume curve: $WANT_VOLTABLE (wrote /contents/cinder_voltable.conf)"
else
    echo "volume curve: keeping existing /contents/cinder_voltable.conf ($("$BB" cat /contents/cinder_voltable.conf 2>/dev/null))"
fi
# 1f3b) the tables `wm1a` and `w1` need. A stock NW-A50 has only its own 1291 set, and Cinder does
#       not ship Sony's files: they are Sony's copyright, not Cinder's to license (install.md, "The
#       volume curve tables"). So they come from where the user already has them —
#         /contents/<name>          copied to the top of the player's drive over USB, by the PC
#                                   installer (fetched from Sony's update server) or by hand
#       — and are installed ONLY when they are byte-for-byte Sony's file. This is the step where a
#       file from the user-writable drive enters root-owned /system, and cinder-voltable writes what
#       it finds there straight into the codec, so the hash is checked again on the copy that lands.
#       Every install looks, whatever curve is chosen, so the curve can be changed later over USB
#       without a reinstall; a table installed earlier stays when no candidate is found.
#       VT_DIR must match CINDER_DIR in src/cinder-voltable.c and the launcher's check below.
VT_DIR=/system/vendor/cinder/audio_dac
vt_sha() { "$BB" sha256sum "$1" 2>/dev/null | "$BB" cut -d' ' -f1; }
vt_take() {  # vt_take <name> <sha256> <candidate>... — install the first candidate that IS Sony's <name>
    vt_name="$1"; vt_want="$2"; shift 2
    for vt_cand in "$@"; do
        [ -f "$vt_cand" ] || continue
        vt_got="$(vt_sha "$vt_cand")"
        if [ "$vt_got" != "$vt_want" ]; then
            echo "WARN: $vt_cand is not Sony's $vt_name (SHA-256 ${vt_got:-unreadable}) — not installed"
            continue
        fi
        # 755 on BOTH levels, explicitly: this runs as root with umask 077, so mkdir -p made them
        # 0700 and the launcher — uid 100 — could not see a table that was there (device,
        # 2026-09-14: "no install has supplied" with the file present). Root-owned is the trust
        # boundary; nobody else can write here either way.
        "$BB" mkdir -p "$VT_DIR" 2>/dev/null
        "$BB" chmod 755 "${VT_DIR%/audio_dac}" "$VT_DIR" 2>/dev/null
        "$BB" cat "$vt_cand" > "$VT_DIR/$vt_name.tmp" 2>/dev/null
        if [ "$(vt_sha "$VT_DIR/$vt_name.tmp")" = "$vt_want" ]; then
            "$BB" chmod 644 "$VT_DIR/$vt_name.tmp"
            "$BB" mv -f "$VT_DIR/$vt_name.tmp" "$VT_DIR/$vt_name"
            echo "volume table: installed $vt_name from $vt_cand (SHA-256 matches Sony's)"
            return 0
        fi
        "$BB" rm -f "$VT_DIR/$vt_name.tmp" 2>/dev/null
        echo "WARN: copying $vt_cand to $VT_DIR did not verify — not installed"
    done
    return 1
}
# The hashes are of Sony's own files: the NW-WM1A's ov_127x / ov_dsd_127x, and ov_1280 from the
# same NW-WM1 3.02 image (the curve Walkman One uses).
vt_take ov_127x.tbl     b5dd878b0484c43312f3a93c6675d40d546f78ef7494684991eea0aef8651320 \
    /contents/ov_127x.tbl
vt_take ov_dsd_127x.tbl b777b7e2786f952797e82830d5d17565d03a4758555436a376bf6daff5e50ac7 \
    /contents/ov_dsd_127x.tbl
vt_take ov_1280.tbl     0902981b0b00b5f98eb04d00713f4ddc96f4bb91af76289d8cce15486c30a9c7 \
    /contents/ov_1280.tbl
# Say so here, where the choice lands, as well as at boot, when the chosen curve still has no table.
vt_now="$("$BB" cat /contents/cinder_voltable.conf 2>/dev/null | "$BB" tr -d ' \t\r\n')"
case "$vt_now" in
    wm1a) vt_tbl=ov_127x.tbl ;;
    w1)   vt_tbl=ov_1280.tbl ;;
    *)    vt_tbl="" ;;
esac
if [ -n "$vt_tbl" ] && [ ! -f "/system/usr/share/audio_dac/$vt_tbl" ] && [ ! -f "$VT_DIR/$vt_tbl" ]; then
    echo "WARN: volume curve '$vt_now' needs Sony's $vt_tbl, which this player's firmware does not include and which was not found at the top of the drive — the stock curve stays. Put $vt_tbl on the drive and install again (install.md: The volume curve tables)."
fi

# 1f4) battery/charger reader. The bq24262 charger's registers live under /proc/regmon/bq24262/,
#      root-only, and they are the ONLY source on this device for charge state, the fault code, the
#      input/charge current settings and the battery regulation voltage. sysfs has capacity, status,
#      health and voltage_now and nothing more — there is no fuel gauge here and no current sense.
#      Unlike cinder-fm this helper does NOT chmod the nodes: writing this chip reprograms a lithium
#      battery charger, so it reads them itself and prints. Non-fatal: without it the battery screen
#      shows the four sysfs facts and omits the charger detail.
if [ "$WANT_BATTERY" != 1 ]; then
    echo "components: battery NOT selected — skipping cinder-battery (no charger detail)."
    "$BB" rm -f "$BIN/cinder-battery" 2>/dev/null
elif [ -s "$SRC_BATTERY" ]; then
    "$BB" cat "$SRC_BATTERY" > "$BIN/cinder-battery.tmp" 2>/dev/null
    if whole "$SRC_BATTERY" "$BIN/cinder-battery.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-battery.tmp" 2>/dev/null
        "$BB" chmod 4755 "$BIN/cinder-battery.tmp"
        "$BB" mv -f "$BIN/cinder-battery.tmp" "$BIN/cinder-battery"
        echo "installed setuid helper: $BIN/cinder-battery (mode $("$BB" stat -c %a "$BIN/cinder-battery" 2>/dev/null))"
    else
        echo "WARN: cinder-battery stage empty or cut short — no charger detail on the battery screen."
        "$BB" rm -f "$BIN/cinder-battery.tmp" 2>/dev/null
    fi
else
    echo "WARN: $SRC_BATTERY not staged — no charger detail on the battery screen."
fi

# 1g) audio "sound signature". Installs the switcher and applies the chosen variant by patching
#     three bytes of the stock audio HAL — which ALSA PCM device the output stream opens, and the
#     CPU clock floor held during playback. That is the entirety of what Walkman One's paid sound
#     signature does; see analysis/RE_walkmanone_extract.md. Not setuid: it is a plain script run
#     as root from here, and afterwards by hand.
#     The switcher itself is installed even when the variant is `stock`, so the choice can be
#     changed later on-device without a reinstall. It verifies the library against a known md5
#     before touching it, keeps a pristine .stock backup, and rebuilds every variant from that
#     backup — so variants never stack and a revert is exact. Wholly non-fatal.
if [ -s "$SRC_SIGNATURE" ]; then
    "$BB" cat "$SRC_SIGNATURE" > "$BIN/cinder-signature.sh.tmp" 2>/dev/null
    if whole "$SRC_SIGNATURE" "$BIN/cinder-signature.sh.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-signature.sh.tmp" 2>/dev/null
        "$BB" chmod 755 "$BIN/cinder-signature.sh.tmp"
        "$BB" mv -f "$BIN/cinder-signature.sh.tmp" "$BIN/cinder-signature.sh"
        echo "installed: $BIN/cinder-signature.sh"
        # $WANT_SIGNATURE is whitelist-validated above — it can only ever be one of the six
        # known variant names, so it is safe to pass through to the shell here.
        sh "$BIN/cinder-signature.sh" set "$WANT_SIGNATURE" || \
            echo "WARN: signature '$WANT_SIGNATURE' not applied — audio HAL left as found."
    else
        echo "WARN: cinder-signature.sh stage empty or cut short — signature left as found."
        "$BB" rm -f "$BIN/cinder-signature.sh.tmp" 2>/dev/null
    fi
elif [ "$WANT_SIGNATURE" != stock ]; then
    echo "WARN: $SRC_SIGNATURE not staged but signature=$WANT_SIGNATURE requested — NOT applied."
fi

# 1h) Clear Bass in Walkman One's effect chain (the `chain` component). Same shape as 1g: the
#     switcher is always installed, and it is the switcher that decides whether this player's
#     sound library is one it knows. On any other library `set default` and `set clearbass` both
#     leave the file alone. Wholly non-fatal. See analysis/RE_clear_bass.md section 6.
if [ -s "$SRC_CHAIN" ]; then
    "$BB" cat "$SRC_CHAIN" > "$BIN/cinder-chain.sh.tmp" 2>/dev/null
    if whole "$SRC_CHAIN" "$BIN/cinder-chain.sh.tmp"; then
        "$BB" chown 0:0 "$BIN/cinder-chain.sh.tmp" 2>/dev/null
        "$BB" chmod 755 "$BIN/cinder-chain.sh.tmp"
        "$BB" mv -f "$BIN/cinder-chain.sh.tmp" "$BIN/cinder-chain.sh"
        echo "installed: $BIN/cinder-chain.sh"
        # $WANT_CHAIN is whitelist-validated above: `default` or `clearbass`, nothing else.
        sh "$BIN/cinder-chain.sh" set "$WANT_CHAIN" || \
            echo "WARN: chain '$WANT_CHAIN' not applied — sound library left as found."
    else
        echo "WARN: cinder-chain.sh stage empty or cut short — effect chain left as found."
        "$BB" rm -f "$BIN/cinder-chain.sh.tmp" 2>/dev/null
    fi
elif [ "$WANT_CHAIN" != default ]; then
    echo "WARN: $SRC_CHAIN not staged but chain=$WANT_CHAIN requested — NOT applied."
fi

# 1g2) the retired `mono` component (retired in 0.3.22). Until then the shim could also reach Sony's
#      sound service by taking the place of Wampy's preloaded library, kept byte for byte at
#      $MONO_WAMPY and loaded back from there. `preload` (1g3) now carries it on every player,
#      Wampy or not, so every install gives Wampy its library back if the shim still holds its
#      place. Done before 1g3, so the wrapper's LD_PRELOAD finds Wampy's file where Wampy put it.
MONO_PATH=/system/vendor/unknown321/lib/libsound_service_fw.so   # Wampy's library, in Wampy's folder
MONO_WAMPY=/system/vendor/unknown321/lib/libsound_service_fw.wampy.so
is_mono_shim() { "$BB" grep -q libcinder_mono.so "$1" 2>/dev/null; }
mono_restore() {   # give Wampy its library back, if the shim holds its place
    [ -f "$MONO_PATH" ] && is_mono_shim "$MONO_PATH" || return 0
    if [ -s "$MONO_WAMPY" ]; then
        "$BB" mv -f "$MONO_WAMPY" "$MONO_PATH" && echo "mono: Wampy's library restored to $MONO_PATH"
    else
        "$BB" rm -f "$MONO_PATH" && echo "mono: shim removed (no Wampy library was kept to restore)"
    fi
    "$BB" rm -f /data/cinder/mono_shim_boots 2>/dev/null
}
mono_restore

# 1g3) the shim, on any player: the `preload` component (deploy/cinder-preload.sh).
#      It puts a wrapper in front of Sony's hagodaemon and a guard in the boot
#      script, so the whole of it lives in one script with its own host test
#      (tools/test_preload.sh) and this only decides whether to call it. The script is installed
#      whenever it is staged, selected or not, because it is also what takes the wrapper OFF: an
#      install with the component turned off, and the uninstaller, both run its `remove`.
#      Needs the shim staged ($SRC_MONO, which the PC installer stages with `preload`).
#      Non-fatal throughout: every failure in there leaves Sony's hagodaemon running.
PRELOAD_SH=$BIN/cinder-preload.sh
if [ -s "$SRC_PRELOAD" ]; then
    "$BB" cat "$SRC_PRELOAD" > "$PRELOAD_SH.tmp" 2>/dev/null
    if [ -s "$PRELOAD_SH.tmp" ] && "$BB" cmp -s "$SRC_PRELOAD" "$PRELOAD_SH.tmp"; then
        "$BB" chown 0:0 "$PRELOAD_SH.tmp" 2>/dev/null
        "$BB" chmod 755 "$PRELOAD_SH.tmp"
        "$BB" mv -f "$PRELOAD_SH.tmp" "$PRELOAD_SH"
    else
        "$BB" rm -f "$PRELOAD_SH.tmp" 2>/dev/null
        echo "WARN: preload — cinder-preload.sh did not copy whole; the one on the player (if any) is kept."
    fi
fi
if [ "$WANT_PRELOAD" = 1 ] && [ -s "$SRC_MONO" ]; then
    if [ -s "$PRELOAD_SH" ] && [ -s "$SRC_PRELOAD" ]; then
        sh "$PRELOAD_SH" install "$SRC_HAGOWRAP" "$SRC_MONO" "$SRC_GUARD" \
            || echo "WARN: preload — not installed (see the line above); Sony's hagodaemon is unchanged."
    else
        echo "WARN: preload selected but $SRC_PRELOAD is not staged — nothing installed."
    fi
else
    [ "$WANT_PRELOAD" = 1 ] && echo "WARN: preload selected but $SRC_MONO is not staged — not installed."
    if [ -s "$PRELOAD_SH" ]; then
        sh "$PRELOAD_SH" remove || echo "WARN: preload — could not be removed cleanly (see the line above)."
    fi
fi

# 1g3b) the `fast-boot` component (deploy/cinder-fastboot.sh, host test tools/test_fastboot.sh):
#      Sony's boot-time firmware checks skipped while nothing has changed. Like preload, the script
#      is installed whenever it is staged, because its `remove` is what takes the component off.
#      Non-fatal: every failure in there leaves Sony's script in place.
FASTBOOT_SH=$BIN/cinder-fastboot.sh
if [ -s "$SRC_FASTBOOT" ]; then
    "$BB" cat "$SRC_FASTBOOT" > "$FASTBOOT_SH.tmp" 2>/dev/null
    if [ -s "$FASTBOOT_SH.tmp" ] && "$BB" cmp -s "$SRC_FASTBOOT" "$FASTBOOT_SH.tmp"; then
        "$BB" chown 0:0 "$FASTBOOT_SH.tmp" 2>/dev/null
        "$BB" chmod 755 "$FASTBOOT_SH.tmp"
        "$BB" mv -f "$FASTBOOT_SH.tmp" "$FASTBOOT_SH"
    else
        "$BB" rm -f "$FASTBOOT_SH.tmp" 2>/dev/null
        echo "WARN: fast-boot — cinder-fastboot.sh did not copy whole; the one on the player (if any) is kept."
    fi
fi
if [ "$WANT_FAST_BOOT" = 1 ]; then
    if [ -s "$FASTBOOT_SH" ]; then
        sh "$FASTBOOT_SH" install || echo "WARN: fast-boot — not installed (see the line above); Sony's script is unchanged."
    else
        echo "WARN: fast-boot selected but $SRC_FASTBOOT is not staged — nothing installed."
    fi
elif [ -s "$FASTBOOT_SH" ]; then
    sh "$FASTBOOT_SH" remove || echo "WARN: fast-boot — could not be removed cleanly (see the line above)."
fi

# 1g3c) the `kernel` component (deploy/cinder-kernel.sh, src/cinder-bootimg.c, host test
#      tools/test_kernel.sh): Cinder's kernel in the boot partition. The script and its tool are
#      installed whenever they are staged, because `remove` is what puts Sony's kernel back. The
#      script writes nothing without a saved original that reads back, and puts the original back
#      if its own write does not read back. Non-fatal either way: the rest of the install goes on.
#      None of it goes on a ZX300, so nothing there can write the boot partition.
KERNEL_SH=$BIN/cinder-kernel.sh
for kf in "$SRC_KERNEL_SH:$KERNEL_SH" "$SRC_BOOTIMG:$BIN/cinder-bootimg"; do
    [ "$MODEL" = zx300 ] && break
    ksrc="${kf%%:*}"; kdst="${kf#*:}"
    [ -s "$ksrc" ] || continue
    "$BB" cat "$ksrc" > "$kdst.tmp" 2>/dev/null
    if [ -s "$kdst.tmp" ] && "$BB" cmp -s "$ksrc" "$kdst.tmp"; then
        "$BB" chown 0:0 "$kdst.tmp" 2>/dev/null
        "$BB" chmod 755 "$kdst.tmp"
        "$BB" mv -f "$kdst.tmp" "$kdst"
    else
        "$BB" rm -f "$kdst.tmp" 2>/dev/null
        echo "WARN: kernel — $ksrc did not copy whole; the one on the player (if any) is kept."
    fi
done
if [ "$WANT_KERNEL" = 1 ]; then
    if [ -s "$KERNEL_SH" ] && [ -x "$BIN/cinder-bootimg" ] && [ -s "$SRC_KERNEL" ]; then
        BB="$BB" CINDER_BOOTIMG="$BIN/cinder-bootimg" sh "$KERNEL_SH" install "$SRC_KERNEL" \
            || echo "WARN: kernel — not installed (see the line above); the boot partition is as it was."
    else
        echo "WARN: kernel selected but not staged (this build has no kernel) — nothing installed."
    fi
elif [ -s "$KERNEL_SH" ] && [ -x "$BIN/cinder-bootimg" ]; then
    BB="$BB" CINDER_BOOTIMG="$BIN/cinder-bootimg" sh "$KERNEL_SH" remove \
        || echo "WARN: kernel — Cinder's kernel could not be taken out (see the line above)."
fi

# 1g4) AAC Bluetooth transmit and SBC XQ: the `bt-aac` component (cinder-aac/). Two
#      libraries the wrapper from 1g3 loads into the Bluetooth service, so they go on only where
#      the wrapper is in place; anywhere else nothing would load them. Taken off by every install
#      that does not select it. The switches are flags in /data, written with the others below.
BTAAC_LIB=$VENDOR/lib/preload/BtCommonService.so
BTAAC_FDK=$VENDOR/lib/libfdk-aac-enc.so
BTAAC_IN=0
btaac_put() {  # btaac_put <src> <dst> — temporary name, compared, renamed
    "$BB" cat "$1" > "$2.tmp" 2>/dev/null
    if [ -s "$2.tmp" ] && "$BB" cmp -s "$1" "$2.tmp"; then
        "$BB" chown 0:0 "$2.tmp" 2>/dev/null
        "$BB" chmod 644 "$2.tmp"
        "$BB" mv -f "$2.tmp" "$2" && return 0
    fi
    "$BB" rm -f "$2.tmp" 2>/dev/null
    return 1
}
if [ "$WANT_BT_AAC" = 1 ]; then
    if ! "$BB" grep -q cinder-hagowrap "$SONYBIN/hagodaemon" 2>/dev/null; then
        echo "components: bt-aac needs the 'preload' component in place — not installed."
    elif [ ! -s "$SRC_BTAAC" ] || [ ! -s "$SRC_FDK" ]; then
        echo "WARN: bt-aac selected but its libraries are not staged — nothing installed."
    else
        "$BB" mkdir -p "$VENDOR/lib/preload" 2>/dev/null
        "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/preload" 2>/dev/null   # the service runs as uid 100
        if btaac_put "$SRC_FDK" "$BTAAC_FDK" && btaac_put "$SRC_BTAAC" "$BTAAC_LIB"; then
            BTAAC_IN=1
            echo "bt-aac: installed (AAC from the next start)"
        else
            echo "WARN: bt-aac — a library did not copy whole; not installed."
        fi
    fi
fi
if [ "$BTAAC_IN" = 0 ]; then
    "$BB" rm -f "$BTAAC_LIB" "$BTAAC_FDK" 2>/dev/null
fi

# 1g5) ATRAC on any region: the `atrac` component (src/cinder-atrac.c). Loaded by the wrapper from
#      1g3 into the process that starts with MediaStoreService, which also runs PlayerService, the
#      one caller of DmpFeature::IsFeaturedAtrac. Same rules as 1g4: only where the wrapper is in
#      place, and taken off by every install that does not select it.
ATRAC_LIB=$VENDOR/lib/preload/MediaStoreService.so
ATRAC_IN=0
if [ "$WANT_ATRAC" = 1 ]; then
    if ! "$BB" grep -q cinder-hagowrap "$SONYBIN/hagodaemon" 2>/dev/null; then
        echo "components: atrac needs the 'preload' component in place — not installed."
    elif [ ! -s "$SRC_ATRAC" ]; then
        echo "WARN: atrac selected but its library is not staged — nothing installed."
    else
        "$BB" mkdir -p "$VENDOR/lib/preload" 2>/dev/null
        "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/preload" 2>/dev/null
        if btaac_put "$SRC_ATRAC" "$ATRAC_LIB"; then
            ATRAC_IN=1
            echo "atrac: installed (ATRAC plays from the next start)"
        else
            echo "WARN: atrac — the library did not copy whole; not installed."
        fi
    fi
fi
[ "$ATRAC_IN" = 0 ] && "$BB" rm -f "$ATRAC_LIB" 2>/dev/null

# 1g6) FM recording on the jack: the `fmrec` component (src/cinder-fmrec.c). Loaded by the wrapper
#      into the process that starts with AudioInPlayerService, which reads the radio from hw:0,1.
#      cinder-home shows the RECORD button only while this file is in place. Same rules as 1g5.
FMREC_LIB=$VENDOR/lib/preload/AudioInPlayerService.so
FMREC_IN=0
if [ "$WANT_FMREC" = 1 ]; then
    if ! "$BB" grep -q cinder-hagowrap "$SONYBIN/hagodaemon" 2>/dev/null; then
        echo "components: fmrec needs the 'preload' component in place — not installed."
    elif [ ! -s "$SRC_FMREC" ]; then
        echo "WARN: fmrec selected but its library is not staged — nothing installed."
    else
        "$BB" mkdir -p "$VENDOR/lib/preload" 2>/dev/null
        "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/preload" 2>/dev/null
        if btaac_put "$SRC_FMREC" "$FMREC_LIB"; then
            FMREC_IN=1
            echo "fmrec: installed (RECORD appears on the FM screen from the next start)"
        else
            echo "WARN: fmrec — the library did not copy whole; not installed."
        fi
    fi
fi
[ "$FMREC_IN" = 0 ] && "$BB" rm -f "$FMREC_LIB" 2>/dev/null

# 1g7) The AVRCP watcher (src/cinder-btwatch.c): with the wrapper in place, always. It opens AVRCP
#      when Sony's stack linked A2DP without it, so volume reaches the headphones.
BTWATCH_LIB=$VENDOR/lib/preload/BtCommonService.2.so
if "$BB" grep -q cinder-hagowrap "$SONYBIN/hagodaemon" 2>/dev/null && [ -s "$SRC_BTWATCH" ]; then
    "$BB" mkdir -p "$VENDOR/lib/preload" 2>/dev/null
    "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/preload" 2>/dev/null
    btaac_put "$SRC_BTWATCH" "$BTWATCH_LIB" && echo "btwatch: installed (from the next start)" \
        || { echo "WARN: btwatch — the library did not copy whole; not installed."; "$BB" rm -f "$BTWATCH_LIB"; }
else
    "$BB" rm -f "$BTWATCH_LIB" 2>/dev/null
fi

# 1g6b) NW-A30 series: cinder_a30fm.ko (kernel/modules/), which cinder-fm loads when Sony's board code
#        has left a driverless WM1 microcontroller client on the tuner's I2C address (2-0010). Only on
#        an A30, only with FM on; on an A50 it would refuse to load anyway.
A30FM_KO=$VENDOR/lib/modules/cinder_a30fm.ko
if [ "$WANT_FM" = 1 ] && [ "$MODEL" = a30 ] && [ -s /contents/cinder_a30fm.ko ]; then
    "$BB" mkdir -p "$VENDOR/lib/modules" 2>/dev/null
    "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/modules" 2>/dev/null
    if btaac_put /contents/cinder_a30fm.ko "$A30FM_KO"; then
        echo "fm: NW-A30 tuner fix installed ($A30FM_KO)"
    else
        echo "WARN: cinder_a30fm.ko did not copy whole — FM on this player keeps the slow audio scan."
    fi
else
    "$BB" rm -f "$A30FM_KO" 2>/dev/null
fi

# 1g7) Low-latency USB DAC: the `llusbdac` component. The PC installer downloads cinder-llusbdac's
#      release to the top of the drive; this copies it in only if it is that exact file (the same
#      SHA-256 installer/src/llusbdac.rs pins), because cinder-msc loads it into the kernel. An
#      install that did not bring the file (a package copied over by hand) keeps the one already
#      in place when that is the pinned one: until 12-22 it deleted it, and the switch went with it.
#      755 on lib as well as modules: under umask 077 mkdir -p leaves lib 0700, cinder-home (uid 100)
#      then cannot see the module, and the Low latency row stays hidden. SEEN 2026-12-29 on an NW-ZX300.
# >>> llusbdac
LLUSBDAC_SHA256="e4b8dadf582d1f5563a1c33714cd599b07914b801c61aff5e1374185eb36bb92"
LLUSBDAC_KO=$VENDOR/lib/modules/llusbdac.ko
LLUSBDAC_IN=0
if [ "$WANT_LLUSBDAC" = 1 ]; then
    "$BB" mkdir -p "$VENDOR/lib/modules" 2>/dev/null
    "$BB" chmod 755 "$VENDOR/lib" "$VENDOR/lib/modules" 2>/dev/null
    if [ "$(vt_sha /contents/llusbdac.ko)" = "$LLUSBDAC_SHA256" ] && btaac_put /contents/llusbdac.ko "$LLUSBDAC_KO"; then
        LLUSBDAC_IN=1
        echo "llusbdac: installed (Places ▸ USB-DAC ▸ Low latency)"
    elif [ "$(vt_sha "$LLUSBDAC_KO")" = "$LLUSBDAC_SHA256" ]; then
        LLUSBDAC_IN=1
        echo "llusbdac: already in place"
    else
        echo "WARN: llusbdac selected but /contents/llusbdac.ko is missing, not the released file, or did not copy whole — not installed."
    fi
fi
[ "$LLUSBDAC_IN" = 0 ] && "$BB" rm -f "$LLUSBDAC_KO" 2>/dev/null
"$BB" rm -f /contents/llusbdac.ko 2>/dev/null
# <<< llusbdac

# 1g8) Wi-Fi: the `wifi` component (wifi/, GPL-2.0). Fourteen files into $VENDOR/wifi — four kernel
#      modules, wpa_supplicant, wpa_cli, iw, curl and its CA list, shairport-sync, openssl, and three
#      scripts — and, when the payload has them, the AirPlay 2 receiver and nqptp (WIFI_OPTIONAL: a
#      build without them still installs, and AirPlay 1 runs); then the setuid helper cinder-wifi
#      LAST, because cinder-home shows Settings ▸ Wi-Fi only when the helper and wlan_mt.ko are
#      both there. Nothing loads at boot: the radio stays off until the user switches it on, and
#      the modules load then. The folder is filled under a temporary name and swapped in whole.
#      Unticked, the folder, the helper and the saved network (it holds the password) all go.
# >>> wifi
WIFI_DIR=$VENDOR/wifi
WIFI_FILES="compat.ko cfg80211.ko mtk_wmt_wifi_soc.ko wlan_mt.ko wpa_supplicant wpa_cli iw curl cacert.pem shairport-sync openssl wifi-up.sh wifi-down.sh dhcp.sh"
WIFI_OPTIONAL="shairport-sync-ap2 nqptp libfdk-aac-dec.so"
WIFI_IN=0
if [ "$WANT_WIFI" = 1 ]; then
    wifi_staged=1
    for f in $WIFI_FILES cinder-wifi; do
        case "$f" in cinder-wifi) src=/contents/cinder-wifi ;; *) src=/contents/cinder-wifi-$f ;; esac
        [ -s "$src" ] || wifi_staged=0
    done
    if [ "$wifi_staged" = 0 ]; then
        echo "WARN: wifi selected but its files are not all staged — not installed."
    else
        "$BB" rm -rf "$WIFI_DIR.new" 2>/dev/null
        "$BB" mkdir -p "$WIFI_DIR.new" && "$BB" chmod 755 "$WIFI_DIR.new"
        wifi_ok=1
        for f in $WIFI_FILES; do
            btaac_put "/contents/cinder-wifi-$f" "$WIFI_DIR.new/$f" || { wifi_ok=0; break; }
            case "$f" in *.ko|*.pem) ;; *) "$BB" chmod 755 "$WIFI_DIR.new/$f" ;; esac
        done
        for f in $WIFI_OPTIONAL; do
            [ "$wifi_ok" = 1 ] && [ -s "/contents/cinder-wifi-$f" ] || continue
            if btaac_put "/contents/cinder-wifi-$f" "$WIFI_DIR.new/$f"; then
                "$BB" chmod 755 "$WIFI_DIR.new/$f"
            else
                "$BB" rm -f "$WIFI_DIR.new/$f" 2>/dev/null   # half a binary is worse than none
            fi
        done
        if [ "$wifi_ok" = 1 ]; then
            "$BB" rm -rf "$WIFI_DIR" 2>/dev/null
            "$BB" mv "$WIFI_DIR.new" "$WIFI_DIR" || wifi_ok=0
        fi
        if [ "$wifi_ok" = 1 ]; then
            "$BB" cat /contents/cinder-wifi > "$BIN/cinder-wifi.tmp" 2>/dev/null
            if [ -s "$BIN/cinder-wifi.tmp" ] && "$BB" cmp -s /contents/cinder-wifi "$BIN/cinder-wifi.tmp"; then
                "$BB" chown 0:0 "$BIN/cinder-wifi.tmp" 2>/dev/null
                "$BB" chmod 4755 "$BIN/cinder-wifi.tmp"
                "$BB" mv -f "$BIN/cinder-wifi.tmp" "$BIN/cinder-wifi" && WIFI_IN=1
            fi
        fi
        if [ "$WIFI_IN" = 1 ]; then
            echo "wifi: installed (Places ▸ Wi-Fi)"
            # A starter list of internet radio stations, only where the user has none: theirs is
            # never overwritten.
            if [ ! -f /contents/cinder_radio.txt ] && [ -s /contents/cinder-wifi-cinder_radio.txt ]; then
                "$BB" cp /contents/cinder-wifi-cinder_radio.txt /contents/cinder_radio.txt 2>/dev/null \
                    && echo "wifi: wrote a starter cinder_radio.txt"
            fi
        else
            echo "WARN: wifi — a file did not copy whole; not installed."
        fi
    fi
fi
if [ "$WIFI_IN" = 0 ]; then
    "$BB" rm -f "$BIN/cinder-wifi" "$BIN/cinder-wifi.tmp" 2>/dev/null
    "$BB" rm -rf "$WIFI_DIR" "$WIFI_DIR.new" 2>/dev/null
    [ "$WANT_WIFI" = 1 ] || "$BB" rm -rf /data/cinder/wifi 2>/dev/null
fi
# <<< wifi

# 1g9) Parts (deploy/parts.list): files the app opens only when they are there, such as a language's
#      words and font. Each line: the file, then the components that bring it, each as id=default
#      (the answer when the saved choices do not name it); one ticked is enough.
#      Whatever else is in the folder goes. Without the list nothing here is touched.
# >>> parts
PARTS_DIR=$VENDOR/parts
PARTS_LIST=/contents/cinder-parts.list
if [ ! -s "$PARTS_LIST" ]; then
    echo "parts: no cinder-parts.list staged — the ones on the player are left as they are."
else
    "$BB" mkdir -p "$PARTS_DIR" 2>/dev/null
    "$BB" chmod 755 "$PARTS_DIR" 2>/dev/null
    PARTS_KEEP=" "
    while read -r f ids; do
        case "$f" in ''|'#'*|*/*) continue ;; esac
        for id in $ids; do
            case "$id" in *=1) d=1 ;; *) d=0 ;; esac
            v="CINDER_$(echo "${id%=*}" | "$BB" tr 'a-z' 'A-Z' | "$BB" tr '-' '_')"
            [ "$(comp_bool "$v" "$d")" = 1 ] || continue
            PARTS_KEEP="$PARTS_KEEP$f "
            btaac_put "/contents/cinder-part-$f" "$PARTS_DIR/$f" \
                || echo "WARN: parts — $f did not copy whole; not installed."
            break
        done
    done < "$PARTS_LIST"
    for p in "$PARTS_DIR"/*; do
        case "$PARTS_KEEP" in *" ${p##*/} "*) ;; *) "$BB" rm -f "$p" 2>/dev/null ;; esac
    done
    echo "parts:$PARTS_KEEP"
fi
# <<< parts

# 2) back up the ORIGINAL .appcfg BEFORE writing anything. If this fails we must NOT touch
#    the .appcfg (otherwise the stock launch config is lost with no .real to restore).
#    A backup that names Cinder's launcher is no backup: the owner's player carried one from
#    2026-09-22, and restoring it after the uninstaller deleted the launcher leaves appmgr no Home
#    app to start. So the backup must name something else, and when neither file does, it is
#    Sony's own four lines, which are the same on stock 1.02 and Walkman One 3.02.
# >>> stock-appcfg — tools/test_migrate.sh runs these lines as they are
stock_appcfg() {
    "$BB" cat <<'STOCK_EOF'
name: HgrmMediaPlayerApp
command: HgrmMediaPlayerApp
type: Home
hidden: false
STOCK_EOF
}
good_backup() {
    [ -s "$1" ] && "$BB" grep -q '^type: Home' "$1" && "$BB" grep -q '^command: ' "$1" \
        && ! "$BB" grep -q cinderhome-launch "$1"
}
if ! good_backup "$APPCFG.real"; then
    if good_backup "$APPCFG"; then
        "$BB" cat "$APPCFG" > "$APPCFG.real.tmp" 2>/dev/null
    else
        stock_appcfg > "$APPCFG.real.tmp"
    fi
    if good_backup "$APPCFG.real.tmp"; then
        "$BB" chmod 0644 "$APPCFG.real.tmp"
        "$BB" mv -f "$APPCFG.real.tmp" "$APPCFG.real"
        echo "backed up Sony's .appcfg -> .appcfg.real"
    else
        "$BB" rm -f "$APPCFG.real.tmp" 2>/dev/null
        echo "ERROR: failed to back up $APPCFG -> .appcfg.real. ABORT (no .appcfg change)."
        sync; cleanup_mounts; exit 0
    fi
fi
# <<< stock-appcfg

# 3) write the launcher ATOMICALLY (temp -> verify -> mv). A truncated launcher would fail to
#    exec cinder-home AND never run the counter -> no auto-revert. Quoted heredoc = verbatim.
#    (The launcher runs at NORMAL boot, where /system/bin/sh + standard tools are available.)
"$BB" cat > "$LAUNCH.tmp" <<'LAUNCH_EOF'
#!/system/bin/sh
# cinder-home launcher — appmgr execs this (via the repointed .appcfg command:). It runs
# cinder-home behind a BAD-BOOT COUNTER so a failed/HUNG launch reverts to the stock Qt app
# WITHOUT a wbrt restore. The stock Qt binary is never modified.
#
# SAFETY MODEL (rewritten 2026-06-26 after a hung launch required wbrt):
#  * The counter is incremented HERE every boot and persisted (sync). It is reset to 0 ONLY by
#    cinder-home itself, after it has proven healthy (painted + survived its risky init). So a
#    HANG — which never resets the counter — ACCUMULATES across (force-)reboots and auto-reverts
#    after MAXBAD. (The old launcher reset the counter on a blind 60 s timer, which a hung
#    process "survives" → it never accumulated → soft-brick. That bug is removed.)
#  * ESCAPES, weakest dependency first (each works when the one below it cannot):
#      1. USB cable connected at boot          -> stock. No fs, no shell, no counter. Always works,
#         except the ONE boot after an install: the installer's pass stands it down so the updated
#         player comes back on Cinder with the cable in (see CABLE_PASS below).
#     1b. POWER pressed while the logo shows    -> stock. No fs either: reads the kernel log.
#         (added 2026-09-11 — NOT yet verified on hardware; the cable escape stays until it is)
#      2. /contents/cinderhome_off  (USB-MSC)  -> stock. Needs a mountable /contents.
#      3. /contents/cinderhome_clear (USB-MSC) -> clears the latch and retries.
#      4. bad-boot counter hits MAXBAD         -> stock, automatically. Needs a writable /data.
#      5. Settings ▸ Boot to stock (in Cinder)  -> stock ONCE, then back. Needs Cinder to be running,
#         so it is the weakest of the five — but it is the only one reachable with NO CABLE, and
#         unlike the others it is self-undoing, so it cannot strand the user on stock.
#
# WHERE THE STATE LIVES (moved off /contents 2026-07-26, after a hard brick):
#   The counter used to live on /contents. That is the WORST possible home for a safety net here:
#     - /contents is VFAT (no journal) on /emmc@contents, so an unclean unmount corrupts it;
#     - it is the ONLY partition handed to the PC for USB-MSC (init.rc: `service unmount_msc1
#       /system/bin/umount /contents`), so it is repeatedly yanked away at runtime.
#   When it failed to mount, the counter write went nowhere AND the old `>/contents/cinderhome.log`
#   redirect on the exec line failed — so sh exited without exec'ing, appmgr rebooted, and the
#   counter never advanced. Result: a logo boot-loop that could NEVER auto-revert. Required wbrt.
#   State now lives on /data (ext4, journaled, `usrdata /emmc@usrdata /data ext4 discard` per
#   /bin/mount_partition), which USB-MSC never touches. /contents keeps only the human-facing
#   escapes, so recovery over USB-MSC still works without a shell.
STATE=/data/cinder
BOOTCOUNT=$STATE/bootcount
DISABLED=$STATE/DISABLED_badboot
OFF=$STATE/off
# MSC-reachable escapes (read-only here — /contents may be absent, so every use is guarded)
MSC_OFF=/contents/cinderhome_off        # drop this file over USB-MSC -> boot stock
MSC_CLEAR=/contents/cinderhome_clear    # drop this file over USB-MSC -> clear the latch, try again
# ONE-SHOT stock boot, armed from Cinder's own Settings ▸ Boot to stock row. Deliberately NOT the
# same thing as $OFF: it is CONSUMED on the boot it fires, so the boot after that returns to Cinder.
# That matters because it is the only escape a user can reach with NO CABLE, and a persistent latch
# would then be one-way — you could leave Cinder without a cable but not come back without one.
# Written to both filesystems: /data is journaled and reliable, /contents is visible over USB-MSC.
ONCE=$STATE/once_stock
MSC_ONCE=/contents/cinderhome_once
# 4, not 2. cinder-home clears the counter ~8 s after its first painted frame, so a genuinely
# healthy boot is "proven" almost immediately — but a developer reboot inside that window still
# costs one count, and MAXBAD=2 meant a single impatient reboot could latch the device to stock
# permanently. 4 gives real margin while still auto-reverting a build that truly never paints.
MAXBAD=4
REAL=/system/vendor/sony/bin/HgrmMediaPlayerApp           # untouched stock Qt app
HOME_BIN=/system/vendor/cinder/bin/cinder-home
export LD_LIBRARY_PATH="/system/vendor/sony/lib:/system/vendor/cinder/lib:/system/lib:/usr/lib:/lib:$LD_LIBRARY_PATH"

# HAND SONY'S EQ BACK ON THE WAY TO STOCK (2026-10-04, DEVICE_CHECKLIST 27.5). Cinder puts its
# ten-band EQ in the path and the sound service keeps that choice; Sony's player draws the six-band
# and never selects it, so its equalizer moved and nothing was heard. Settings > Boot to stock
# fixes that itself. Every OTHER road to stock ends here, in a shell that cannot call a service.
#
# So: `cinder-home --stock-eq`, a helper that sets the selector and exits. It is an escape-path
# dependency, and the ladder rule is that an escape depends on less than what it rescues. Hence:
#   * ONE SHOT. $EQ_MARK is written when Cinder is started (run_home) and SPENT HERE BEFORE the
#     helper runs. If the helper hangs, crashes, or takes the device down with it, the next boot
#     finds no marker and goes to stock exactly as it did before this existed.
#   * If the marker cannot be removed, nothing runs: fail toward the old behaviour.
#   * In the BACKGROUND, output discarded or appended by a subshell. Sony's app is exec'd at once
#     and never waits for it. The helper ends itself after 10 s (alarm, default action).
#   * No marker (stock was never left, or Cinder already handed back) -> nothing runs at all.
EQ_MARK=/data/cinder/eq_owned
stock_eq_handback() {
    [ -f "$EQ_MARK" ] || return 0
    rm "$EQ_MARK" 2>/dev/null
    [ -f "$EQ_MARK" ] && return 0
    [ -x "$HOME_BIN" ] || return 0
    ( "$HOME_BIN" --stock-eq >> /data/cinder/cinderhome.log 2>&1 & ) 2>/dev/null
    true
}
run_stock() { stock_eq_handback; exec "$REAL" "$@"; }

# WHY EVERY ESCAPE BELOW SAYS SO FIRST (issue #16, 2026-09-21). Every rung of the ladder leaves by
# exec'ing Sony's app, and all of them run BEFORE the log is chosen further down — so a player that
# landed on stock left NO evidence of which rung took it there. The reporter of #16 had a perfect
# install log and an empty drive: no `cinderhome.log` at all, and no way to tell "the cable sent me
# to stock" from "the app never started". On the stable channel there is no adb either, so there was
# nothing anyone could ask them for.
#
# One line, appended to both filesystems, before each hand-over. It cannot break an escape: it is a
# simple command inside a subshell with its output discarded, never a redirection on `exec` (the
# 2026-07-26 shape), and a failure to write is ignored. /contents first because that is the one the
# user can read over USB-MSC; /data because that is the one that is always mounted.
breadcrumb() {
    for _b in /contents/cinderhome.log /data/cinder/cinderhome.log; do
        ( echo "cinderhome-launch: $* -> stock" >> "$_b" ) 2>/dev/null
    done
    true
}

# ── USB CABLE ESCAPE (re-added 2026-07-26) ────────────────────────────────────────────────────
# Plug the cable in and boot -> stock. This is the ONLY escape that needs no filesystem, no shell
# and no working counter, so it is checked FIRST, before anything that could itself fail. It is
# what would have recovered the 2026-07-26 brick without wbrt: /contents was gone, so every
# file-based escape was unreachable, but the cable was always available.
#
# It was removed 2026-07-25 because it means "charge overnight -> wake up on stock". That
# tradeoff is now resolved the other way round — recovery beats convenience — with an explicit
# opt-out for cable-heavy dev sessions (dev has adb, so it loses nothing by opting out).
#   /data/cinder/cable_escape_off       persistent, invisible to USB-MSC
#   /contents/cinderhome_cable_off      settable over USB-MSC
# A missing file leaves the escape ON, so a broken fs fails toward recovery, never away from it.
usb_connected() {
    for p in /sys/class/android_usb/android0/state \
             /sys/class/power_supply/usb/online \
             /sys/class/power_supply/usb/present; do
        [ -r "$p" ] || continue
        case "$(cat "$p" 2>/dev/null)" in CONFIGURED|CONNECTED|1) return 0;; esac
    done
    return 1
}
# Cost is zero on a cable-free boot: nothing sleeps unless a cable is actually present. The 3 s
# re-check rejects the transient CONNECTED blip the gadget emits while enumerating.
#
# FIRST BOOT AFTER AN INSTALL: the escape stands down ONCE (added 2026-09-14). The installer tells
# people not to unplug the player while it updates, so the boot that follows an install always has
# a cable in — and this escape sent every one of them to Sony's player, which looks exactly like a
# failed install ("it refuses to switch into your bootloader now", the first community tester).
# install_cinderhome.sh writes $CABLE_PASS after its sanity gate; this spends it.
#   * SPENT BEFORE IT IS HONOURED, on every boot, cable or not. The pass covers the next boot and
#     no other, whether or not the new build ever starts: it never waits on the app it would rescue.
#     A build that hangs on that boot costs one more restart, and the restart escapes.
#   * HONOURED ONLY IF THE DELETE WORKED. A pass that cannot be removed would stand the escape down
#     on every boot, so a failed rm leaves the escape armed — this fails toward stock.
#   * /data only, never /contents: it is not a switch a PC or a person can leave set.
#   * Nothing else stands down. POWER in the logo (1b) and the bad-boot counter cover this boot.
# cinder-home also deletes a leftover pass once it has proven healthy (mark_healthy_maybe).
CABLE_PASS=$STATE/cable_pass_once
CABLE_PASS_SPENT=0
if [ -e "$CABLE_PASS" ]; then
    rm "$CABLE_PASS" 2>/dev/null; sync
    [ -e "$CABLE_PASS" ] || CABLE_PASS_SPENT=1
fi
if [ "$CABLE_PASS_SPENT" = 0 ] \
   && [ ! -f /data/cinder/cable_escape_off ] && [ ! -f /contents/cinderhome_cable_off ] \
   && usb_connected; then
    sleep 3
    if usb_connected; then
        breadcrumb "a USB cable was connected at boot (rung 0; /data/cinder/cable_escape_off opts out)"
        run_stock "$@"
    fi
fi

# ── POWER-KEY ESCAPE (added 2026-09-11) ───────────────────────────────────────────────────────
# Press POWER once while the Sony logo is up -> stock. Asked for after the cable escape stranded a
# user who force-restarted while charging: "charge overnight -> wake up on stock" is the price the
# cable escape was always known to carry, and this is the same escape without it.
#
# IT ASKS THE KERNEL, NOT THE KEY. This launcher runs ~10 s after power-on, and holding POWER that
# long is not an option: past about eight seconds the PMIC's own forced reset takes over (measured
# 2026-09-11). So the question is not "is it held now" but "was it pressed during boot" —
# and the kernel already records that. The key driver logs every change of the power key with its
# boot timestamp (copied from the device 2026-09-11; busybox's dmesg drops the "<4>" prefix):
#     <4>[    0.434815] (1)[28:pmic_thread_kth]kpd: Power Key generate, pressed=1
#     <4>[    0.871671] (0)[28:pmic_thread_kth]kpd: Power Key generate, pressed=0
#     <4>[    3.576327] (0)[28:pmic_thread_kth]kpd: Power Key generate, pressed=1    <- pressed in the logo
#     <4>[    3.576368] (0)[28:pmic_thread_kth]kpd: (pressed) HW keycode =116 using PMIC
# The PMIC reports the key once at ~0.43 s, before the input device exists (0.83 s): the press that
# powered the device on, and present on a software reboot nobody touched as well. Everything after
# it is a real change. So a PRESS at or after PWRKEY_AFTER_S is POWER going down again on purpose. A
# long hold to power on is one press — its release logs pressed=0 and never counts, however late.
#
# THE FIRST VERSION NEVER FIRED. It looked for "[pwrkey_int_handler] Release pwrkey", which the
# kernel prints only before the key driver takes over at ~0.8 s, so no line could carry 2 s. On
# hardware 2026-09-11 21:20: POWER pressed at 3.58 s, and the boot went to Cinder.
#
# A press before the kernel starts (roughly the first second or two of the logo) is not logged at
# all, and one after this launcher runs (~10 s) is too late: tell people "press POWER once or twice
# while the logo is up", not "the instant it appears".
#
# Same dependency class as the cable escape — the kernel log and a shell, no filesystem — so it is
# checked before /contents for the same reason. A missing or unreadable log, or a line with no
# timestamp, reads as "not pressed": this fails toward Cinder, never toward stock.
PWRKEY_AFTER_S=2
klog() { /xbin/busybox dmesg 2>/dev/null || dmesg 2>/dev/null; }
pwrkey_pressed_during_boot() {
    _k="$(klog | grep 'pressed')"
    [ -n "$_k" ] || return 1
    set -f                      # the lines are full of [..] — they must never be globbed
    _ifs=$IFS
    IFS='
'
    _hit=1
    for _l in $_k; do
        # A press, not a release. The second form is printed while kpd_show_hw_keycode=1 (it is).
        case "$_l" in *"Power Key generate, pressed=1"*|*"(pressed) HW keycode =116"*) ;; *) continue ;; esac
        # "<5>[    6.201337] (0)[28:..." -> "6". The first "[" opens the timestamp whether or not
        # busybox kept the "<5>" level prefix; no timestamp leaves text that is not a number.
        _t="${_l#*\[}"; _t="${_t%%]*}"; _t="${_t%%.*}"; _t="${_t##* }"
        case "$_t" in ''|*[!0-9]*) continue ;; esac
        if [ "$_t" -ge "$PWRKEY_AFTER_S" ]; then _hit=0; break; fi
    done
    IFS=$_ifs
    set +f
    return $_hit
}
if pwrkey_pressed_during_boot; then
    breadcrumb "POWER was pressed during boot (rung 1)"
    run_stock "$@"
fi

# /contents present? Cinder's DB, settings, art cache and log all live there, and a missing
# /contents is the signature of a corrupt vfat — exactly the state that bricked the device on
# 2026-07-26. Fail to stock: Sony's app degrades gracefully with no content, and the user gets a
# usable UI to work from instead of a logo loop. In a healthy boot /contents is mounted long
# before appmgr runs us (init.rc `on fs` -> mount_partition, then prepare_contentroot.sh), so
# this cannot false-trip on a mount race.
contents_up() { grep -q " /contents " /proc/mounts 2>/dev/null; }
if ! contents_up; then
    breadcrumb "/contents is not mounted"
    run_stock "$@"
fi

# MSC ESCAPE — clear the latch without a shell: drop /contents/cinderhome_clear over USB-MSC.
# Consumed here (deleted) so it fires exactly once. Honoured only if the delete worked, like the cable
# pass: a file that stays would clear the counter on every boot.
# One `rm` per file, no -f: this shell's rm reads -f as a FILE NAME and stops at its first failure,
# so `rm -f` here removed nothing and this escape never worked (found 2026-11-16).
if [ -f "$MSC_CLEAR" ]; then
    rm "$MSC_CLEAR" 2>/dev/null
    if [ ! -e "$MSC_CLEAR" ]; then
        for _f in "$DISABLED" "$OFF" "$BOOTCOUNT"; do rm "$_f" 2>/dev/null; done
        sync
    fi
fi

# SELF-HEALING LATCH: a bad-boot revert used to be permanent — the off flag is checked below
# before anything counts, and NOTHING in the running app ever clears it (the app can't: it never
# gets to run while the flag is set). So a single false trip meant "boots to stock forever" until
# the flags were removed by hand over USB-MSC. Here: if a NEWER cinder-home binary has been
# installed since the latch was written, that is a deliberate "try again" signal from the
# developer, so clear the latch and give the new build its chance. If the shell lacks `-nt` the
# test just fails and we leave the latch alone (safe fallback).
if [ -f "$DISABLED" ] && [ "$HOME_BIN" -nt "$DISABLED" ] 2>/dev/null; then
    for _f in "$DISABLED" "$OFF" "$BOOTCOUNT"; do rm "$_f" 2>/dev/null; done; sync
fi

# ONE-SHOT stock boot: consume the flag and hand over. Checked BEFORE the counter is incremented,
# because this is a deliberate user choice, not a failed boot — it must not spend a bad-boot life.
if [ -f "$ONCE" ] || [ -f "$MSC_ONCE" ]; then
    rm "$ONCE" 2>/dev/null
    rm "$MSC_ONCE" 2>/dev/null
    sync
    breadcrumb "boot to stock, once (asked for in Settings)"
    run_stock "$@"
fi

# explicit disable / missing binary -> stock, no counting
[ -f "$OFF" ] && { breadcrumb "$OFF is set (uninstalled, or a bad-boot revert)"; run_stock "$@"; }
[ -f "$MSC_OFF" ] && { breadcrumb "$MSC_OFF is on the drive"; run_stock "$@"; }
[ ! -x "$HOME_BIN" ] && { breadcrumb "$HOME_BIN is missing or not executable"; run_stock "$@"; }

# THE COUNTER MUST BE PERSISTABLE OR WE DO NOT RUN. This is the rule whose absence caused the
# brick: if the counter can't be written, a hung build accumulates nothing and loops forever with
# no way out. No working safety net -> don't take the risk. Proven by write-then-read-back, not by
# a `[ -w ]` test, because a full or read-only fs passes -w and still fails the write.
mkdir -p "$STATE" 2>/dev/null
wtest() { echo probe > "$STATE/.wtest" 2>/dev/null && [ "$(cat "$STATE/.wtest" 2>/dev/null)" = "probe" ]; }
# A FULL /data (#46). The album-cover cache is the one thing in $STATE that grows with the library,
# and it is disposable: the app rebuilds it. A large library filled the 35 MB volume with covers,
# this probe failed, and every boot after went to stock, so the app never ran to make room. Make
# room here, once, and ask again. Busybox when it is there (one process for a thousand files);
# otherwise plain `rm` per file, because this shell's rm takes no -f.
if ! wtest && [ -d "$STATE/artcache" ]; then
    if [ -x /xbin/busybox ]; then
        /xbin/busybox rm -rf "$STATE/artcache" 2>/dev/null
    else
        for _f in "$STATE"/artcache/*; do rm "$_f" 2>/dev/null; done
        rmdir "$STATE/artcache" 2>/dev/null
    fi
    sync
    ART_FREED="/data was full - removed the album-cover cache to make room (it rebuilds)"
fi
if ! wtest; then
    breadcrumb "$STATE cannot be written, so the bad-boot counter has no safety net"
    run_stock "$@"
fi
rm "$STATE/.wtest" 2>/dev/null

# bad-boot counter: increment + persist FIRST. cinder-home resets it once healthy.
n=0; [ -f "$BOOTCOUNT" ] && n=$(cat "$BOOTCOUNT" 2>/dev/null)
# a partial write could leave non-numeric garbage -> treat as 0 (don't let `$(())`/`[ -ge ]` error)
case "$n" in ''|*[!0-9]*) n=0;; esac
n=$((n + 1)); echo "$n" > "$BOOTCOUNT"; sync
if [ "$n" -ge "$MAXBAD" ]; then
    touch "$OFF" "$DISABLED"; sync
    # mirror the latch onto /contents so it is VISIBLE over USB-MSC — the user can see why they
    # are on stock, and `cinderhome_clear` next to it is the documented way back.
    touch /contents/cinderhome_DISABLED_badboot 2>/dev/null; sync
    breadcrumb "$n boots without a healthy start (the latch; drop /contents/cinderhome_clear to retry)"
    run_stock "$@"
fi

# Hand over to cinder-home (replaces this process; keeps the appmgr-expected name/args).
# THE REDIRECT MUST NOT BE ABLE TO STOP THE EXEC. `exec cmd >file` that cannot open `file` makes
# sh exit WITHOUT exec'ing — appmgr then sees no foreground app and reboots. With the log on
# /contents that turned "vfat won't mount" into an unrecoverable logo loop (2026-07-26 brick).
# So: prove the log path opens first, fall back to /data (ext4), and if neither opens, run with
# the inherited stdio rather than not running at all.
# The probe MUST run in a SUBSHELL. `:` is a POSIX *special builtin*, and a redirection failure
# on a special builtin makes the shell EXIT (dash: rc=2) instead of returning non-zero — so the
# plain `: > "$LOGF" || LOGF=fallback` form dies before it can fall back, reproducing the exact
# no-exec-then-appmgr-reboot bug it was written to prevent. A subshell contains the exit.
can_write() { ( : > "$1" ) 2>/dev/null; }
# Keep ONE previous boot's log. Both `exec > "$LOGF"` and can_write's probe truncate, so a boot
# that crashed erased the evidence of its own crash as soon as the next boot started — twice on
# 2026-07-26, including the frozen-panel boot whose log was the whole diagnosis. One rename makes
# the failing boot readable from the boot after it (`tools/flash.sh --cat cinderhome.log.1`).
# NO `-f` HERE. This device's /bin/mv is toolbox, and toolbox mv REJECTS the flag outright —
# `mv -f a b` prints "failed on '-f'", returns 255 and MOVES NOTHING (measured on device
# 2026-08-19). So this rotation, added precisely so a crashed boot's log survives into the next
# boot, has never once run: every boot truncated the evidence it was written to keep. Plain `mv`
# overwrites an existing destination on toolbox, which is all this needs.
for l in /contents/cinderhome.log /data/cinder/cinderhome.log; do
    [ -f "$l" ] && mv "$l" "$l.1" 2>/dev/null
done
LOGF=/contents/cinderhome.log
can_write "$LOGF" || LOGF=/data/cinder/cinderhome.log
can_write "$LOGF" || LOGF=""
# Said here, into this boot's own log: written any earlier, the rotation above files it as .1.
[ -n "${ART_FREED:-}" ] && [ -n "$LOGF" ] && ( echo "cinderhome-launch: $ART_FREED" >> "$LOGF" ) 2>/dev/null

# ── CRASH SUPERVISOR ──────────────────────────────────────────────────────────────────────────
# WHY THIS EXISTS: until now the launcher `exec`'d cinder-home, so the shell was GONE. When the
# app died — a segfault, an allocation failure under fragmentation (this process has died that way
# before) — there was nothing left to restart it. appmgr installs a SIGCHLD handler
# (AppManagerService::OnInit: `sigaction(17, ...)`, SA_SIGINFO|SA_RESETHAND) and reboots the device
# on `Application process is killed! appmgrservice will exit...`. So one crash cost a full reboot,
# the user's place in the queue, and a bad-boot life.
#
# WHY STAYING ALIVE WORKS: appmgr's SIGCHLD only fires for its OWN direct child. It fork+execvp's
# THIS SCRIPT (ProcessController::Invoke), and waits on that pid (ProcessController::WaitFinished).
# If the shell stays alive and reaps cinder-home itself, appmgr sees a live, foreground child and
# stays satisfied — the same reason SIGSTOP on the stock Qt app was safe where SIGKILL was not
# (analysis/F_appmgr_home/RE_findings.md §3).
#
# WHAT IT DOES NOT TOUCH: every escape above this line is evaluated BEFORE the first launch and is
# unchanged. The ladder rule still holds — the supervisor is the shell we already are, so it adds
# no dependency the app did not already have, and rung 0 (cable) does not go through it at all.
#
# THE RESPAWN SET IS A WHITELIST, NOT A BLACKLIST. Only deaths that mean "crashed" are respawned;
# an rc we do not recognise falls through to `exit`, which is EXACTLY today's behaviour. So a bug
# in the accounting below degrades to the old reboot-and-count net rather than disabling it.
#   respawn:     132 ILL  133 TRAP  134 ABRT  135 BUS  136 FPE  139 SEGV  141 PIPE  158/159
#   hand back:   0   deliberate exit (Settings ▸ Boot to stock arms its flag then _exit(0), and
#                    relies on appmgr rebooting us — respawning would break it)
#                42  self-diagnosed fatal (guard/watchdog `_exit(42)`): die fast, reboot. It records
#                    itself in /data/cinder/crash_streak; the first one is survived, a second inside
#                    ten healthy minutes latches the bad-boot counter (since 2026-12-12; before that
#                    every one latched, and a single crash cost a trip to a PC)
#                143/137 SIGTERM/SIGKILL — somebody killed us ON PURPOSE (appmgr's
#                    DoKillAndWait, a shutdown, or `kill` from an adb shell). Fighting that would
#                    make the app unkillable.
NO_RESPAWN=$STATE/no_respawn              # kill switch, /data
MSC_NO_RESPAWN=/contents/cinderhome_norespawn   # same, settable over USB-MSC
RESPAWN_MAX_FAST=3        # consecutive crashes inside the healthy window before giving up
RESPAWN_HEALTHY_S=30      # a run at least this long "counts" — it resets the consecutive tally
RESPAWN_MAX_TOTAL=10      # absolute cap per boot, so a 31-s crash cycle cannot loop forever

# WIRED VOLUME CURVE. load_sony_driver installs the stock output volume table on every boot, so the
# choice has to be re-applied on every boot too — this is not an install-time patch.
#
# The stock A50 table wastes 40 of the 120 steps (vol 40-60 and 100-120 are both dead, measured in
# analysis/RE_volume_pop.md) and coarsens toward the top where the volume pop is worst. cinder-
# voltable is setuid-root because the tables go into /proc/icx_audio_cxd3778gf_data/, which the
# launcher (uid 100, like the app) cannot write.
#
# Best-effort and deliberately quiet on failure: a missing helper or an unreadable conf leaves the
# table the boot script loaded, which is exactly what the device does without any of this. Nothing here may stop a
# boot — the audio path is already up by now either way.
VOLTABLE_CONF=/contents/cinder_voltable.conf
VOLTABLE_BIN=/system/vendor/cinder/bin/cinder-voltable   # same dir as HOME_BIN above
# To cinderhome.log as well as logcat. Until 2026-09-13 these lines went to logcat only, and the
# reference device failed to apply its chosen curve on every boot with nobody able to see why.
# $LOGF is picked above and run_home APPENDS to it, so a line written here survives the launch.
vt_log() {
    log "$1"
    [ -n "$LOGF" ] && ( echo "cinderhome-launch: $1" >> "$LOGF" ) 2>/dev/null
    true
}
# The conf is required, and an empty read does nothing: /contents can be unreadable for the first
# ~10 s of a boot, and treating "could not read" as the default would lift the limit on a player
# set to `region`. The installer always writes the conf, `stock` unless chosen otherwise.
if [ -x "$VOLTABLE_BIN" ] && [ -f "$VOLTABLE_CONF" ]; then
    vt=$(cat "$VOLTABLE_CONF" 2>/dev/null | tr -d " \t\r\n")
    case "$vt" in
        stock)
            # The A50's own curve, PLAIN — Cinder's default since 2026-09-29, at the owner's
            # request. Sony's boot script loads the quieter `_cew` table on players sold where
            # volume is restricted (CEW2 and KR3 in Wampy's jack measurements); this replaces it on
            # every boot, so those players lose the regional limit. On every other player it is the
            # table the boot script already loaded. `region` below keeps the old behaviour.
            # analysis/RE_volume_tables.md.
            if "$VOLTABLE_BIN" stock >/dev/null 2>&1; then
                vt_log "volume curve: stock applied (A50 curve, no regional limit)"
            else
                vt_log "volume curve: cinder-voltable stock FAILED — the boot script's table stays"
            fi
            ;;
        region)
            # Apply NOTHING: keep the table Sony's boot script chose for this player's region,
            # restriction included.
            vt_log "volume curve: region — keeping the table the boot script loaded"
            ;;
        wm1a|w1)
            # Both need a table a STOCK NW-A50 DOES NOT HAVE: only its own 1291 set ships. An
            # install puts the user's own copy in Cinder's directory once its SHA-256 matches Sony's
            # (step 1f3b above); Walkman One keeps the WM1A one in its gain_l directory. The helper
            # checks each candidate's content, so a file with the right NAME is not enough — its
            # rc 4 below means none of them held the right table. Look first, so the log says why.
            case "$vt" in wm1a) vt_tbl=ov_127x.tbl ;; *) vt_tbl=ov_1280.tbl ;; esac
            if [ ! -f "/system/usr/share/audio_dac/$vt_tbl" ] && [ ! -f "/system/vendor/cinder/audio_dac/$vt_tbl" ] && [ ! -f "/system/etc/.mod/gain/gain_l/$vt_tbl" ]; then
                vt_log "volume curve: '$vt' needs Sony's $vt_tbl, which this player's firmware does not include and no install has supplied — the boot script's table stays (put it at the top of the drive and install again)"
            elif "$VOLTABLE_BIN" "$vt" >/dev/null 2>&1; then
                vt_log "volume curve: $vt applied"
            else
                vt_log "volume curve: cinder-voltable $vt FAILED — no copy of the $vt table found, the boot script's table stays"
            fi
            ;;
        curve,*)
            # Sound > Advanced > Volume curve: the owner's own curve, `curve,BASE,P0,...,P120`,
            # written by cinder-home. The helper checks every number (a curve that goes down is
            # refused), so a hand-edited line can do no more than fail here.
            vt_args=$(echo "$vt" | tr ',' ' ')
            if "$VOLTABLE_BIN" $vt_args >/dev/null 2>&1; then
                vt_log "volume curve: custom applied ($vt_args)"
            else
                vt_log "volume curve: custom '$vt' FAILED — the boot script's table stays"
            fi
            ;;
        "") : ;;
        *)  vt_log "volume curve: unknown value '$vt' in $VOLTABLE_CONF — the boot script's table stays" ;;
    esac
fi

# FM TUNER: load the driver and open its registers.
#
# Sony SHIPS radio-si4708icx.ko and never loads it — there is no `insmod` for it anywhere in the
# stock ramdisk. On this project's reference device the only thing that ever did was Wampy's
# `init.wampy.rc`, so Cinder inherited a working tuner without owning the reason it worked. On a
# clean stock install, or after Wampy is removed, /proc/regmon/Si4708icx does not exist and every
# FM feature that reads the chip degrades to the ~90-second audio band scan.
#
# cinder-fm loads the module (if needed) and widens the two regmon nodes. It is setuid-root, takes
# no arguments and touches one fixed path list, so running it unconditionally at boot costs a fork.
#
# It also has to be RUN, which it previously was not: the helper was built and installed by every
# release and invoked by nothing, so the nodes it exists to open stayed root-only.
#
# Best-effort and quiet: a device without the helper, or a kernel that refuses the module, keeps
# the audio-scan fallback. Nothing here may stop a boot.
FM_BIN=/system/vendor/cinder/bin/cinder-fm
if [ -x "$FM_BIN" ]; then
    if "$FM_BIN" >/dev/null 2>&1; then
        log "fm: tuner registers open"
    else
        log "fm: cinder-fm could not open the tuner registers — the slow audio scan stays"
    fi
fi

# Kill switch: restores the pre-supervisor `exec`. The escape for the escape — a file drop over
# USB-MSC needs strictly less than the supervisor it disables.
if [ -f "$NO_RESPAWN" ] || [ -f "$MSC_NO_RESPAWN" ]; then
    ( : > "$EQ_MARK" ) 2>/dev/null     # as run_home does: see stock_eq_handback
    [ -n "$LOGF" ] && exec "$HOME_BIN" "$@" >"$LOGF" 2>&1
    exec "$HOME_BIN" "$@"
fi

# Clock with the fewest dependencies available: procfs, which the kernel guarantees. Contained in
# a command substitution so a read failure cannot take the shell down (the `:`-special-builtin
# lesson). Unreadable -> 0 -> every run looks "fast" -> we escalate to stock sooner, which is the
# safe direction to fail.
uptime_s() {
    s=$( (read u _ < /proc/uptime && echo "${u%%.*}") 2>/dev/null )
    case "$s" in ''|*[!0-9]*) s=0;; esac
    echo "$s"
}
can_append() { ( : >> "$1" ) 2>/dev/null; }
log_sv() {
    echo "cinderhome-launch: $*"
    [ -n "$LOGF" ] && ( echo "cinderhome-launch: $*" >> "$LOGF" ) 2>/dev/null
    true
}
# Said here, not at rung 0: the log is only chosen above. DEVICE_CHECKLIST 11.9 looks for this line.
if [ "$CABLE_PASS_SPENT" = 1 ]; then
    log_sv "cable escape stood down for this boot: first boot after an install (the pass is spent)"
fi
# The redirect rides on a SIMPLE COMMAND, never on `exec`. A redirection failure on a simple
# command is just a non-zero rc; on `exec` it makes sh exit WITHOUT running anything, which is the
# precise shape of the 2026-07-26 brick. /contents also legitimately disappears mid-session during
# USB-MSC, so this path has to survive the log going away — hence the re-probe every launch.
# AND IT RE-PICKS, it does not just give up. /contents goes away during BOOT too, not only during
# USB-MSC: the gadget binds this vfat partition as a LUN at 10.1, 11.1 and 12.7 s
# (`fsg_store_file file=/emmc@contents`, dmesg 2026-09-04) and cinder-home starts at 10.17 s. A
# can_append miss in that window used to drop the redirect for the whole launch, so the app's
# stdout went to whatever fd the launcher had inherited and the boot produced NO log at all — the
# 2026-09-04 boot where suspend silently failed to arm left 0 bytes for exactly this reason.
# /data is ext4, mounted at 3.98 s, and the MSC gadget never touches it, so it is the location
# that actually survives; /contents stays first only because the user can read it over USB.
run_home() {
    # Cinder is about to own the EQ selector: see stock_eq_handback. A failed write only means no
    # hand-back later, which is how it was before.
    ( : > "$EQ_MARK" ) 2>/dev/null
    if [ -n "$LOGF" ] && can_append "$LOGF"; then
        "$HOME_BIN" "$@" >>"$LOGF" 2>&1
    elif can_append /data/cinder/cinderhome.log; then
        "$HOME_BIN" "$@" >>/data/cinder/cinderhome.log 2>&1
    else
        "$HOME_BIN" "$@"
    fi
}

fast=0
total=0
while : ; do
    # A hot-swap (`mv` a new binary over the live one) can land between two launches. Missing or
    # non-executable is not a crash to respawn into — hand the boot to stock instead of burning
    # the whole budget on rc=126/127.
    [ -x "$HOME_BIN" ] || { log_sv "$HOME_BIN vanished mid-session — falling back to stock"; run_stock "$@"; }

    t0=$(uptime_s)
    run_home "$@"
    rc=$?
    # Every run after this one is a respawn, and appmgr will not foreground it: cinder-home has to
    # bring itself up (see `respawn:` in main.cpp).
    export CINDER_RESPAWN=1
    t1=$(uptime_s)
    ran=$((t1 - t0))
    [ "$ran" -lt 0 ] && ran=0

    case "$rc" in
        # 43 = cinder-home asked to be restarted: a Sony call hung, its client libraries are unusable
        # for the life of that process, and a new one has new ones (2026-12-13). Not a crash, so it
        # spends none of the respawn budget and touches no counter. Once per boot here as well as in
        # the app: a second ask is handed back, and appmgr's reboot is the cure then.
        43) if [ "${restarts:-0}" -lt 1 ]; then
                restarts=1
                log_sv "cinder-home asked to be restarted after ${ran}s (Sony IPC was dead) — restarting it"
                continue
            fi
            log_sv "cinder-home asked to be restarted again — handing back to appmgr"
            exit "$rc" ;;
        132|133|134|135|136|139|141|158|159) ;;    # a crash — fall through and respawn
        # 126/127 = the shell could not START the file (truncated or half-copied binary, missing
        # library, bad permissions; issue #62's black screen). Exiting here would hand appmgr a
        # dead app and leave no Home app at all; a retry would fail the same way. Straight to stock.
        126|127) log_sv "$HOME_BIN could not be started (rc=$rc) — handing this boot to the Sony player"
                 run_stock "$@" ;;
        *) log_sv "cinder-home exited rc=$rc after ${ran}s (not a crash) — handing back to appmgr"
           exit "$rc" ;;
    esac

    total=$((total + 1))
    if [ "$ran" -ge "$RESPAWN_HEALTHY_S" ]; then fast=0; else fast=$((fast + 1)); fi
    log_sv "cinder-home CRASHED rc=$rc after ${ran}s (respawn $total, $fast consecutive fast)"

    # Give up for THIS BOOT ONLY — deliberately not a latch. A crash after the app has already run
    # healthily is a different animal from one that never paints: the bad-boot counter above is the
    # net for "never paints", and latching on a runtime crash is how a device ends up stuck on
    # stock forever (2026-07-26). The next boot tries Cinder again.
    #   Handing over mid-session is itself unproven — appmgr already has its Foreground ACK from
    # the instance that just died. If the Qt app cannot re-handshake, appmgr times out and reboots,
    # which lands on the bad-boot counter. That is the failure branch of a failure branch, and it
    # ends at stock either way.
    if [ "$fast" -ge "$RESPAWN_MAX_FAST" ]; then
        log_sv "$fast crashes each under ${RESPAWN_HEALTHY_S}s — handing this boot to the Sony player"
        run_stock "$@"
    fi
    if [ "$total" -ge "$RESPAWN_MAX_TOTAL" ]; then
        log_sv "$total crashes this boot — handing this boot to the Sony player"
        run_stock "$@"
    fi

    sleep 1
done
# end of cinderhome-launch.sh
LAUNCH_EOF
# Verify the launcher wrote fully before activating it: its last line, whole. The line looked for
# before (the exec) stands 90 lines above the end, so a write cut off in the crash supervisor passed.
if ! "$BB" grep -q '^# end of cinderhome-launch\.sh$' "$LAUNCH.tmp" 2>/dev/null; then
    echo "ERROR: launcher write was truncated. ABORT (no .appcfg change; stock intact)."
    "$BB" rm -f "$LAUNCH.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
"$BB" chmod 0755 "$LAUNCH.tmp"
"$BB" mv -f "$LAUNCH.tmp" "$LAUNCH"
echo "wrote launcher: $LAUNCH"

# 4) repoint the .appcfg command: at the launcher, ATOMICALLY. This is THE most brick-sensitive
#    write: a truncated/empty .appcfg means appmgr can't launch ANY Home app, and the launcher
#    (hence the bad-boot counter) never runs -> unrecoverable soft-brick. So: write temp, VERIFY
#    it parses, then mv over the live one (rename is atomic on one fs). Keep name/type/hidden =
#    the stock Home contract; matches the stock 4-line format exactly.
"$BB" cat > "$APPCFG.tmp" <<'APPCFG_EOF'
name: HgrmMediaPlayerApp
command: /system/vendor/cinder/bin/cinderhome-launch.sh
type: Home
hidden: false
APPCFG_EOF
if ! "$BB" grep -q '^command: /system/vendor/cinder/bin/cinderhome-launch.sh$' "$APPCFG.tmp" \
   || ! "$BB" grep -q '^type: Home$' "$APPCFG.tmp"; then
    echo "ERROR: new .appcfg failed verification — NOT activating (stock .appcfg untouched)."
    "$BB" rm -f "$APPCFG.tmp" 2>/dev/null; sync; cleanup_mounts; exit 0
fi
"$BB" chmod 0644 "$APPCFG.tmp"
"$BB" mv -f "$APPCFG.tmp" "$APPCFG"
echo "repointed $APPCFG command: -> $LAUNCH"

# ── FINAL SANITY GATE ─────────────────────────────────────────────────────────────────────
# A half/broken install must boot to working STOCK, never soft-brick. Verify every piece the
# boot path needs; if ANY is wrong, restore the stock .appcfg (revert) before rebooting.
ok=1
[ -x "$BIN/cinder-home" ]    || { echo "sanity: cinder-home not executable"; ok=0; }
[ -x "$LAUNCH" ]             || { echo "sanity: launcher not executable"; ok=0; }
"$BB" grep -q 'cinderhome-launch.sh' "$APPCFG" 2>/dev/null || { echo "sanity: .appcfg not repointed"; ok=0; }
[ -x "$SONYBIN/HgrmMediaPlayerApp" ] || { echo "sanity: STOCK revert target missing!"; ok=0; }
[ -s "$APPCFG.real" ]       || { echo "sanity: .appcfg.real backup missing"; ok=0; }
if [ "$ok" != 1 ]; then
    echo "!! SANITY FAILED — reverting .appcfg to stock so the device boots normally."
    if [ -s "$APPCFG.real" ]; then
        # chmod before the move: under this script's umask 077 the temp file is 0600 root:root,
        # and appmgr (uid 100) must READ the .appcfg — an unreadable one launches no Home app.
        "$BB" cat "$APPCFG.real" > "$APPCFG.tmp" && "$BB" chmod 0755 "$APPCFG.tmp" \
            && "$BB" mv -f "$APPCFG.tmp" "$APPCFG"
        echo "   restored stock .appcfg."
    fi
    sync; cleanup_mounts
    echo "== install ABORTED safely; device will boot the stock UI. =="
    exit 0
fi

# 4b) Out of Wampy's folder. Until 2026-10-24 Cinder lived in
#     /system/vendor/unknown321, the folder Wampy's installer makes. Everything above went to
#     $VENDOR and the .appcfg now names the launcher there, so the old copies are dead weight.
#     Only after that, and only Cinder's own files, by name: on a player that has Wampy, Wampy's
#     files stay where they are, and the folder goes only once nothing is left in it. An old
#     wrapper that is still in place (step 1g3 failed) skips a shim it cannot find.
# >>> migrate — tools/test_migrate.sh runs these lines as they are
OLD=/system/vendor/unknown321
if [ -d "$OLD" ] && "$BB" grep -q "^command: $LAUNCH\$" "$APPCFG" 2>/dev/null; then
    # Volume tables an older install took in (step 1f3b) come along: the drive may no longer have them.
    for t in "$OLD"/usr/share/cinder/audio_dac/*.tbl; do
        [ -f "$t" ] && [ ! -f "$VT_DIR/${t##*/}" ] || continue
        "$BB" mkdir -p "$VT_DIR" 2>/dev/null
        "$BB" chmod 755 "$VT_DIR" 2>/dev/null
        "$BB" mv -f "$t" "$VT_DIR/" && echo "migrate: volume table ${t##*/} moved to $VT_DIR"
    done
    for f in cinder-home cinderhome-launch.sh cinder-umount cinder-gpunode cinder-power cinder-msc \
             cinder-clock cinder-fm cinder-voltable cinder-battery cinder-probe cinder-signature.sh \
             cinder-chain.sh cinder-preload.sh launch-probe.sh; do
        "$BB" rm -f "$OLD/bin/$f" "$OLD/bin/$f.tmp" 2>/dev/null
    done
    "$BB" rm -f "$OLD/lib/libcinder_mono.so" "$OLD/lib/libfdk-aac-enc.so" \
        "$OLD/lib/preload/BtCommonService.so" "$OLD/lib/preload/MediaStoreService.so" \
        "$OLD/lib/preload/AudioInPlayerService.so" "$OLD/HgrmMediaPlayerApp.appcfg.real" 2>/dev/null
    "$BB" rm -rf "$OLD/usr/share/cinder" 2>/dev/null
    for d in lib/preload lib bin usr/share usr ""; do
        "$BB" rmdir "$OLD/$d" 2>/dev/null
    done
    if [ -d "$OLD" ]; then
        echo "migrate: Cinder's files are out of $OLD; left there: $("$BB" ls -A "$OLD" | "$BB" tr '\n' ' ')"
    else
        echo "migrate: Cinder's files are out of $OLD, and the folder is gone"
    fi
fi
# <<< migrate

# fresh install = enabled: clear any prior disable/bad-boot flags, on BOTH the current /data
# location and the legacy /contents one (an upgrade from a pre-2026-07-26 build leaves those).
"$BB" mkdir -p /data/cinder 2>/dev/null
# OWNED BY 100:100, not root. Same umask-077 trap as $VT_DIR above, but one step worse: the
# launcher does not merely READ this directory, it WRITES it — it removes cable_pass_once and
# creates bootcount — and removing a file needs write permission on the DIRECTORY, which a
# root-owned 0755 does not give uid 100. `mkdir -p` as root with umask 077 leaves 0700 root:root,
# so on the device (Walkman One 3.02, 2026-09-21) the launcher could not spend the cable pass:
# CABLE_PASS_SPENT stayed 0, the cable escape fired on EVERY boot, and the player came up on
# Sony's app with no bootcount and no breadcrumb — indistinguishable from "Cinder never started".
# uid 100 is `system`, which is what appmgr (hagoromo2, `user system`) execs the Home app as.
"$BB" chown 100:100 /data/cinder 2>/dev/null
"$BB" chmod 0755 /data/cinder 2>/dev/null
"$BB" rm -f /data/cinder/off /data/cinder/DISABLED_badboot /data/cinder/once_stock 2>/dev/null
# bootcount is written as 0, not removed: cinder-guard.sh runs before the launcher and reads a
# missing count as "appmgr never exec'd the launcher", so the first boot after every install was
# logged as that failure and counted against the guard. Owned by 100 for the reason above: the
# launcher rewrites it.
echo 0 > /data/cinder/bootcount
"$BB" chown 100:100 /data/cinder/bootcount 2>/dev/null
"$BB" chmod 0644 /data/cinder/bootcount 2>/dev/null
# The post-install cable pass ($CABLE_PASS in the launcher above). The installer tells people not to
# unplug, so the boot after this one has a cable in, and without the pass it lands on Sony's player
# and the install looks as if it failed. Written only past the sanity gate, so an aborted install
# never leaves one; the launcher spends it on the next boot. 0644 for the same umask reason as
# search_on below. VERIFIED BY READ-BACK and gated on the /data mount at the top: until 0.3.8 an
# unverified `echo >` here could "succeed" onto the updater's ramdisk, print the OK line, and
# still never reach the launcher — a write that is not read back is a write that did not
# happen (issue #14).
# >>> cable-pass — tools/test_cable_pass.sh runs these lines as they are
if [ "$DATA_MOUNTED" = 1 ] \
   && echo 1 > /data/cinder/cable_pass_once 2>/dev/null \
   && [ "$("$BB" cat /data/cinder/cable_pass_once 2>/dev/null)" = "1" ]; then
    "$BB" chown 100:100 /data/cinder/cable_pass_once 2>/dev/null
    "$BB" chmod 644 /data/cinder/cable_pass_once 2>/dev/null
    echo "cable pass: the next boot starts Cinder with the cable in"
else
    echo "WARN: the cable pass could not be written — the first start after this install will"
    echo "      show the stock player while the cable is in. Unplug the cable, hold POWER to"
    echo "      switch the player off, and switch it on without the cable to start Cinder."
fi
# <<< cable-pass
# Library search: an opt-in component with no files, so the choice itself is what gets installed.
# A flag in /data/cinder — machine-written state, off the MSC volume a PC can edit — that
# cinder-home reads at startup. Written or removed on EVERY install, so an Update that turns it
# off really does.
if [ "$WANT_SEARCH" = 1 ]; then
    # 0644 explicitly: this runs as root, cinder-home as uid 100, and a root umask of 077 leaves a
    # flag the app can never open — which is exactly what an `adb shell` write produced.
    echo 1 > /data/cinder/search_on 2>/dev/null && "$BB" chmod 644 /data/cinder/search_on 2>/dev/null \
        && echo "library search: on"
else
    "$BB" rm -f /data/cinder/search_on 2>/dev/null
    echo "library search: off"
fi
# Audiobooks: the same shape again. The flag decides whether the files under LEARNING are set apart
# as books (and the Library gets its book button) or stay in the music lists, so it is written or
# removed on EVERY install, and an Update that turns it off really does. 0644 for the same umask
# reason. The listener's places (/contents/cinder_books.tsv) are never touched here.
if [ "$WANT_AUDIOBOOKS" = 1 ]; then
    echo 1 > /data/cinder/audiobooks_on 2>/dev/null && "$BB" chmod 644 /data/cinder/audiobooks_on 2>/dev/null \
        && echo "audiobooks: on"
else
    "$BB" rm -f /data/cinder/audiobooks_on 2>/dev/null
    echo "audiobooks: off"
fi
# Track previews: the search shape, a Places row and nothing else. Written or removed on every install.
if [ "$WANT_PREVIEW" = 1 ]; then
    echo 1 > /data/cinder/preview_on 2>/dev/null && "$BB" chmod 644 /data/cinder/preview_on 2>/dev/null \
        && echo "track previews: on"
else
    "$BB" rm -f /data/cinder/preview_on 2>/dev/null
    echo "track previews: off"
fi
# Scrobble log: ON by default, so the flag records the OFF choice. Same rules as search_on. Nothing
# to do for unknown321/scrobbler here: cinder-home stands down by itself while that one runs.
if [ "$WANT_SCROBBLE" = 1 ]; then
    "$BB" rm -f /data/cinder/scrobble_off 2>/dev/null
    echo "scrobble log: on"
else
    echo 1 > /data/cinder/scrobble_off 2>/dev/null && "$BB" chmod 644 /data/cinder/scrobble_off 2>/dev/null \
        && echo "scrobble log: off"
fi
# Bluetooth AAC and SBC XQ (1g4): read by the library when the Bluetooth service starts. Written
# only when the library went on, so a flag never outlives it. 0644 for the same umask reason.
if [ "$BTAAC_IN" = 1 ]; then
    echo 1 > /data/cinder/bt_aac 2>/dev/null && "$BB" chmod 644 /data/cinder/bt_aac 2>/dev/null
else
    "$BB" rm -f /data/cinder/bt_aac 2>/dev/null
fi
if [ "$BTAAC_IN" = 1 ] && [ "$WANT_BT_SBC_XQ" = 1 ]; then
    echo 1 > /data/cinder/bt_sbc_xq 2>/dev/null && "$BB" chmod 644 /data/cinder/bt_sbc_xq 2>/dev/null \
        && echo "sbc xq: on"
else
    [ "$WANT_BT_SBC_XQ" = 1 ] && echo "components: bt-sbc-xq needs bt-aac as well — not installed."
    "$BB" rm -f /data/cinder/bt_sbc_xq 2>/dev/null
fi
# Languages: one checkbox each (CINDER_LANG_<TAG>=1). Every ticked tag goes to the player as it is,
# so a new language needs no change here; none ticked, or no answers at all, means English only.
# 0644 for the same umask reason as search_on.
LANGS="$("$BB" grep -E '^CINDER_LANG_[A-Z0-9_]+=1[[:space:]]*$' "$COMPONENTS" 2>/dev/null \
    | "$BB" cut -d= -f1 | "$BB" cut -c13-)"
if [ -n "$LANGS" ]; then
    echo "$LANGS" > /data/cinder/languages 2>/dev/null && "$BB" chmod 644 /data/cinder/languages 2>/dev/null \
        && echo "languages: $(echo "$LANGS" | "$BB" tr "\n" " ")"
else
    "$BB" rm -f /data/cinder/languages 2>/dev/null
    echo "languages: EN"
fi
"$BB" rm -f /contents/cinderhome_off /contents/cinderhome_bootcount /contents/cinderhome_DISABLED_badboot /contents/cinderhome_once 2>/dev/null
echo "cleared prior disable flags (fresh install = enabled)"
echo "left staged binary at $SRC (safe to delete once cinder-home is confirmed)"
sync
cleanup_mounts
echo "== done. reboot to normal; appmgr launches cinder-home as the Home app. =="
echo "   SAFETY: a failed/hung launch AUTO-REVERTS to stock after 4 boots (no wbrt)."
echo "   Escapes, in order of how little they depend on:"
echo "     1. boot with the USB CABLE CONNECTED -> stock. Needs no filesystem, always works —"
echo "        except the NEXT boot, which ignores the cable once so Cinder starts with it in."
echo "     2. create /contents/cinderhome_off over USB-MSC -> stock."
echo "     3. create /contents/cinderhome_clear over USB-MSC -> clears the latch, tries again"
echo "        (same as tools/flash.sh --clear-latch)."
echo "   NOTE (1) means charging at boot lands on stock. Turn it off for cable-heavy dev with"
echo "   /data/cinder/cable_escape_off or /contents/cinderhome_cable_off."
echo "   Or just install a newer cinder-home binary — the launcher self-heals when it is newer."
echo "   logs: /contents/cinderhome.log (falls back to /data/cinder/cinderhome.log)."
exit 0
