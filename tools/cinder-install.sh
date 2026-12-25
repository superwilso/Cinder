#!/usr/bin/env bash
# cinder-install.sh — one-command build + adb install for Cinder on the NW-A55.
#
# Pure-Linux, adb-only. No MSC mode, no .UPG, no usbipd. Builds the dev channel
# (or stable with --stable), pushes the binary to /data/local/tmp (ext4, safe
# from MSC), kills the running cinder-home cleanly with the no-respawn flag
# armed (so /system isn't busy), does an atomic temp→cmp→mv swap, reboots.
# Keeps a one-step rollback on /data.
#
# Usage:
#   tools/cinder-install.sh                # build dev + install + reboot
#   tools/cinder-install.sh --no-build     # skip build, install existing dist/dev/
#   tools/cinder-install.sh --stable       # use stable channel (NO adb next boot!)
#   tools/cinder-install.sh --full         # also push + chmod 4755 the setuid helpers
#   tools/cinder-install.sh --preload      # also the `preload` component: hagodaemon wrapper,
#                                          #   boot guard and mono shim (deploy/cinder-preload.sh), and
#                                          #   the AAC library where it is already installed
#   tools/cinder-install.sh --fast-boot    # also the `fast-boot` component: Sony's boot-time
#                                          #   firmware checks skipped (deploy/cinder-fastboot.sh)
#   tools/cinder-install.sh --v4           # the old v0.4 app from dist/v4-<channel>/. --rollback
#                                          # puts the previous binary back, or the v0.4 one it kept
#   tools/cinder-install.sh --keep-escape  # a dev player whose owner keeps the cable escape off:
#                                          #   refuse unless bootcount reads 0 and no library scan
#                                          #   is running, then put cable_escape_off back after
#   tools/cinder-install.sh --rollback     # restore previous binary from /data/cinder/
#   tools/cinder-install.sh --logs         # tail /contents/cinderhome.log
#   tools/cinder-install.sh --status       # device + install health check
#   tools/cinder-install.sh -h             # this help
#
# The launcher (cinderhome-launch.sh) is installed on EVERY run, not just --full. It is the
# recovery ladder — bad-boot counter, escapes, crash supervisor — and must never be older than the
# app it supervises. --status reports whether the device's copy matches this tree.
#
# Prereqs:
#   - adb in PATH (apt install android-tools-adb)
#   - dev channel already installed (adb only exists once cinder-home dev is running)
#   - bash cinder-home/build.sh <channel> works (cross toolchain set up)
#
# FIRST INSTALL: this script CANNOT do the first install — adb only exists after
# the dev channel is running. For the one-time first install, put the device in
# MSC mode and run:  sudo tools/flash.sh install

set -euo pipefail

# ─── paths ─────────────────────────────────────────────────────────────────
SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SELF/.." && pwd)"

# ─── colors ────────────────────────────────────────────────────────────────
if [ -t 1 ]; then
    C_R=$'\e[31m'; C_G=$'\e[32m'; C_Y=$'\e[33m'; C_B=$'\e[36m'; C_0=$'\e[0m'
else
    C_R=; C_G=; C_Y=; C_B=; C_0=
fi
info() { printf '%s==>%s %s\n' "$C_B" "$C_0" "$*"; }
ok()   { printf '%s ok %s %s\n' "$C_G" "$C_0" "$*"; }
say()  { printf '%s\n' "$*"; }
warn() { printf '%swarn%s %s\n' "$C_Y" "$C_0" "$*" >&2; }
die()  { printf '%s err %s %s\n' "$C_R" "$C_0" "$*" >&2; exit 1; }
# adb push, quiet when it works; under `set -e` a bare failed push ended the script with no word.
push() { adb push "$1" "$2" >/dev/null || die "could not copy ${1##*/} to the player's $2 (is /data full? adb shell df /data)"; }

# ─── args ──────────────────────────────────────────────────────────────────
CHANNEL="dev"
DO_BUILD=1
MODE="install"
FULL=0
PRELOAD=0
FASTBOOT=0
KEEP_ESCAPE=0
while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) DO_BUILD=0; shift;;
        --stable)   CHANNEL="stable"; shift;;
        --dev)      CHANNEL="dev"; shift;;
        --full)     FULL=1; shift;;
        --preload)  PRELOAD=1; shift;;
        --fast-boot) FASTBOOT=1; shift;;
        --keep-escape) KEEP_ESCAPE=1; shift;;
        --v4)       export CINDER_APP=4; shift;;
        --v5)       export CINDER_APP=5; shift;;   # the default
        --logs)     MODE="logs"; shift;;
        --status)   MODE="status"; shift;;
        --rollback) MODE="rollback"; shift;;
        -h|--help)  awk 'NR==1 { next } /^#/ { sub(/^# ?/, ""); print; next } /^$/ { next } { exit }' "$0"; exit 0;;
        *) die "unknown arg: $1 (try --help)";;
    esac
done

DIST="$REPO/cinder-home/dist/$CHANNEL"
[ "${CINDER_APP:-}" = 4 ] && DIST="$REPO/cinder-home/dist/v4-$CHANNEL"
BIN="$DIST/cinder-home"
INSTALL_PATH="/system/vendor/cinder/bin/cinder-home"
STAGE="/data/local/tmp/cinder-home.new"
BACKUP="/data/cinder/cinder-home.last"
NORESPAWN="/data/cinder/no_respawn"
HELPERS_DIR="/system/vendor/cinder/bin"

# THE LAUNCHER. Until 2026-08-26 this script installed the binary and the setuid helpers and left
# cinderhome-launch.sh alone, because only a full .UPG flash rewrites it. That was wrong, and the
# device proved it: cinder-home was dated 08-26, the helpers 08-25, and the launcher 08-12 —
# two weeks and several features stale.
#
# WHY THAT MATTERS MORE THAN A STALE BINARY: the launcher IS the recovery ladder. It is the
# bad-boot counter, the cable/flag escapes, and the crash supervisor. A device carrying a launcher
# older than the app it supervises is running its escapes at one version and the thing they rescue
# at another — the exact inversion the ladder rule exists to forbid. Concretely, that device had
# no crash supervisor at all, so an ordinary SIGPIPE left it with no Home app and burned a
# bad-boot life on the reboot that followed.
#
# So the launcher now ships on EVERY install, from the single source of truth it has always had —
# the heredoc inside deploy/install_cinderhome.sh — and it is verified on the host before the
# device is touched.
LAUNCHER_SRC="$REPO/cinder-home/deploy/install_cinderhome.sh"
LAUNCHER_PATH="/system/vendor/cinder/bin/cinderhome-launch.sh"
LAUNCHER_STAGE="/data/local/tmp/cinderhome-launch.sh.new"
LAUNCHER_BACKUP="/data/cinder/cinderhome-launch.sh.last"

# ─── helpers ───────────────────────────────────────────────────────────────
require_adb() {
    command -v adb >/dev/null 2>&1 || die "adb not in PATH (apt install android-tools-adb)"
    [ "$(adb get-state 2>/dev/null)" = "device" ] || die "no adb device connected (run: adb devices)"
}

# `adb shell` exits 0 on this player whatever its command did, so a yes is a word, not a status.
on_player() { [ "$(adb shell "$1 && echo yes" 2>/dev/null | tr -d '\r' | tail -n 1)" = yes ]; }

# Run the swap script and say whether the new binary went in. The reboot at its end drops adb.
run_swap() {
    local said
    said="$(adb shell "sh /data/local/tmp/_cinder_swap.sh" 2>&1 | tee /dev/stderr || true)"
    [[ "$said" == *"[swap] installed: "* ]]
}

# Cut the launcher out of the installer heredoc. Same awk as cinder-home/tools/test_launcher.sh,
# deliberately — if the two ever extracted differently, the launcher the tests exercise would not
# be the launcher the device runs, and the tests would be worth nothing.
extract_launcher() {  # $1 = destination path
    awk "/<<'LAUNCH_EOF'/{f=1;next} /^LAUNCH_EOF\$/{f=0} f" "$LAUNCHER_SRC" > "$1"
}

# Verify an extracted launcher on the HOST, before any of it reaches the device.
#
# This is the one file where a silent corruption is unrecoverable from software: a launcher that
# does not exec anything leaves a device that boots to nothing, and the only way back is the
# cable-at-boot escape, which is a rung this script has just borrowed. So the checks are
# deliberately blunt and every one of them is fatal.
verify_launcher() {  # $1 = path to the extracted launcher
    local f="$1" lines
    [ -s "$f" ] || die "launcher extraction produced an empty file — is the LAUNCH_EOF heredoc still in $LAUNCHER_SRC?"
    lines="$(wc -l < "$f")"
    [ "$lines" -ge 200 ] || die "launcher extraction produced only $lines lines — expected 200+; the heredoc markers have moved"
    [ "$(head -1 "$f")" = "#!/system/bin/sh" ] || die "extracted launcher does not start with #!/system/bin/sh"
    # The same sanity grep install_cinderhome.sh runs before it writes the file. If the launcher
    # cannot exec cinder-home, installing it is how a device stops booting.
    grep -q 'exec "\$HOME_BIN"' "$f" || die "extracted launcher never execs \$HOME_BIN — refusing to install it"
    # And its last line, whole: a launcher cut off after the exec above is still valid-looking shell.
    [ "$(tail -n 1 "$f")" = "# end of cinderhome-launch.sh" ] || die "extracted launcher has no last line — cut off; refusing to install it"
    # Catch a truncation or a mangled quote that the greps above would sail past.
    bash -n "$f" 2>/dev/null || die "extracted launcher is not valid shell (bash -n failed) — refusing to install it"
}

# ─── status mode ───────────────────────────────────────────────────────────
if [ "$MODE" = "status" ]; then
    require_adb
    info "device: $(adb shell getprop ro.product.model 2>/dev/null | tr -d '\r')"
    info "running cinder-home:"
    # `ps | grep`, not pidof — this device has neither pidof nor pgrep, and `pidof` there prints
    # "pidof: not found" and exits non-zero, which reads as "not running" for any process at all.
    adb shell 'p=$(ps 2>/dev/null | grep /system/vendor/cinder/bin/cinder-home | grep -v grep | awk "{print \$2}" | head -1); [ -n "$p" ] && echo "    pid: $p — running" || echo "    not running"' 2>/dev/null
    info "installed binary:"
    # This device's toolbox `ls -la` prints `perms user group size date time name` — SEVEN fields,
    # with no link-count column and no owner/group split into more. The GNU layout these field
    # numbers were written for has nine, so \$5 was the DATE and the line reported "2026-08-26
    # bytes". Size is \$4, date \$5, time \$6.
    adb shell "[ -f $INSTALL_PATH ] && ls -la $INSTALL_PATH | awk '{print \"    \"\$4\" bytes, mtime \"\$5\" \"\$6}' || echo '    NOT INSTALLED'" 2>/dev/null
    info "rollback available:"
    adb shell "[ -f $BACKUP ] && echo '    yes: $BACKUP' || echo '    no'" 2>/dev/null
    info "helpers installed:"
    for h in cinder-umount cinder-power cinder-msc cinder-clock cinder-fm cinder-voltable cinder-battery cinder-wifi; do
        adb shell "[ -f $HELPERS_DIR/$h ] && echo '    $h: present' || echo '    $h: -'" 2>/dev/null
    done
    # LAUNCHER FRESHNESS. Worth its own line because a stale launcher is invisible from every
    # other symptom: the app runs, the helpers are present, and the recovery ladder is quietly a
    # different version from the thing it is meant to rescue. That went unnoticed for two weeks.
    info "launcher:"
    _lt="$(mktemp)"
    extract_launcher "$_lt"
    _repo_md5="$(md5sum "$_lt" | awk '{print $1}')"
    _dev_md5="$(adb shell "md5sum $LAUNCHER_PATH 2>/dev/null" 2>/dev/null | awk '{print $1}' | tr -d '\r')"
    rm -f "$_lt"
    if [ -z "$_dev_md5" ]; then
        echo "    NOT INSTALLED — the device has no $LAUNCHER_PATH"
    elif [ "$_dev_md5" = "$_repo_md5" ]; then
        echo "    up to date ($_repo_md5)"
    else
        echo "    STALE — device $_dev_md5, repo $_repo_md5"
        echo "    the recovery ladder on the device is not the one in this tree."
        echo "    run tools/cinder-install.sh to bring it level."
    fi
    adb shell "ls -la $LAUNCHER_PATH 2>/dev/null | awk '{print \"    \"\$4\" bytes, mtime \"\$5\" \"\$6}'" 2>/dev/null
    info "last 10 log lines:"
    adb shell 'tail -10 /contents/cinderhome.log 2>/dev/null || echo "(no log)"' 2>/dev/null | sed 's/^/    /'
    exit 0
fi

# ─── logs mode ─────────────────────────────────────────────────────────────
if [ "$MODE" = "logs" ]; then
    require_adb
    info "tailing /contents/cinderhome.log (Ctrl-C to stop)"
    exec adb shell 'tail -f /contents/cinderhome.log 2>/dev/null || tail -f /tmp/cinderhome.log 2>/dev/null'
fi

# ─── build the on-device swap script (used by install + rollback) ──────────
make_swap_script() {
    local src="$1"  # source path on device
    cat <<SWAPEOF
#!/system/bin/sh
# generated by cinder-install.sh — atomic swap of cinder-home on /system.
set -e

STAGE="$src"
INSTALL_PATH="$INSTALL_PATH"
BACKUP="$BACKUP"
NORESPAWN="$NORESPAWN"
HELPERS_DIR="$HELPERS_DIR"
LAUNCHER_STAGE="$LAUNCHER_STAGE"
LAUNCHER_PATH="$LAUNCHER_PATH"
LAUNCHER_BACKUP="$LAUNCHER_BACKUP"
FULL=$FULL

echo "[swap] source: \$STAGE"
echo "[swap] target: \$INSTALL_PATH"

# 1. backup current binary (for --rollback). Not when the source IS the backup (--rollback): that
#    copied the current binary over the one being restored, so a rollback reinstalled the current.
#    Nor a v0.5 binary over a kept v0.4 one, or two v0.5 installs in a row would lose the only
#    v0.4 there is (11-30).
mkdir -p /data/cinder
if [ -f "\$INSTALL_PATH" ] && [ "\$STAGE" != "\$BACKUP" ]; then
    if [ -f "\$BACKUP" ] && ! grep -q cinder-app5 "\$BACKUP" 2>/dev/null \\
       && grep -q cinder-app5 "\$INSTALL_PATH" 2>/dev/null; then
        echo "[swap] current binary is v0.5: keeping the v0.4 backup at \$BACKUP"
    else
        cp "\$INSTALL_PATH" "\$BACKUP"
        echo "[swap] backed up current binary -> \$BACKUP"
    fi
fi

# 2. arm no-respawn so killing cinder-home doesn't trigger the supervisor
touch "\$NORESPAWN"
#    and take it away however this script ends, or a later crash would leave no Home app
trap 'rm "\$NORESPAWN" 2>/dev/null' EXIT

# 3. remount /system rw and install the HELPERS FIRST — before anything kills the app.
#
# WHY THE ORDER MATTERS: killing cinder-home makes appmgr reboot the device (its SIGCHLD handler
# calls android_reboot when the foreground app goes away), and that reboot lands whenever it lands.
# With the helper loop after the kill it was a RACE, and it showed: one run installed 1 of 6
# helpers, the next installed 3 of 6, both reporting success. The helpers are ordinary files that
# have nothing to do with the running process, so they go in while the device is still calm.
#    remount /system rw (try remount first, fall back to mount-by-source —
#    matches install_cinderhome.sh line 57-58)
echo "[swap] remounting /system rw"
if ! mount -o remount,rw /system 2>/dev/null; then
    mount -t ext4 -o rw,remount /emmc@android /system 2>/dev/null || {
        rm "\$NORESPAWN" 2>/dev/null
        echo "[swap] FAIL: could not remount /system rw"
        exit 1
    }
fi

#    helpers if --full
if [ "\$FULL" = "1" ]; then
    for h in cinder-umount cinder-power cinder-msc cinder-clock cinder-fm cinder-voltable cinder-battery cinder-wifi; do
        if [ -f "/data/local/tmp/\$h.new" ]; then
            cp "/data/local/tmp/\$h.new" "\$HELPERS_DIR/\$h.tmp"
            if cmp "/data/local/tmp/\$h.new" "\$HELPERS_DIR/\$h.tmp"; then
                # ORDER MATTERS: chown CLEARS the setuid bit, so it has to come FIRST. The other
                # way round (2026-08-18) silently shipped cinder-umount as 0755 — the helper still
                # existed, still ran, and could no longer unmount /contents for USB-MSC, which is
                # the whole reason it is setuid.
                chown root:root "\$HELPERS_DIR/\$h.tmp" 2>/dev/null || true
                chmod 4755 "\$HELPERS_DIR/\$h.tmp"
                mv "\$HELPERS_DIR/\$h.tmp" "\$HELPERS_DIR/\$h"
                # Report what is ACTUALLY on disk, not what we asked for — that is how the missing
                # setuid bit went unnoticed.
                #
                # NOTE, and it bit twice on 2026-08-18: this heredoc is UNQUOTED, so the host
                # expands command substitutions, backticks and variables while GENERATING the
                # script. That applies to COMMENTS too. An unescaped substitution here ran on
                # the host with both vars unset and spliced a whole directory listing into the
                # middle of this loop, breaking it. Escape every dollar; no backticks in prose.
                echo "[swap] installed helper: \$h (\$(ls -l "\$HELPERS_DIR/\$h" 2>/dev/null | cut -c1-10))"
            else
                rm "\$HELPERS_DIR/\$h.tmp" 2>/dev/null
                echo "[swap] WARN: \$h copy mismatch, skipped"
            fi
            # The device rm and mv do NOT accept a -f flag; they parse it as a filename and
            # fail with "rm failed for -f" or "Invalid cross-device link". That aborted this
            # very loop after the first helper on 2026-08-18. Redirect stderr, do not force.
            rm "/data/local/tmp/\$h.new" 2>/dev/null
        fi
    done
fi

#    the Wi-Fi files 4a staged: kernel modules and certificates 644, the rest 755.
if [ -d /data/local/tmp/wifi.new ]; then
    for p in /data/local/tmp/wifi.new/*; do
        [ -f "\$p" ] || continue
        f="\${p##*/}"
        cp "\$p" "/system/vendor/cinder/wifi/\$f.tmp" && cmp "\$p" "/system/vendor/cinder/wifi/\$f.tmp" || {
            rm "/system/vendor/cinder/wifi/\$f.tmp" 2>/dev/null; echo "[swap] WARN: wifi/\$f copy mismatch, skipped"; continue; }
        case "\$f" in *.ko|*.pem) chmod 644 "/system/vendor/cinder/wifi/\$f.tmp" ;; *) chmod 755 "/system/vendor/cinder/wifi/\$f.tmp" ;; esac
        mv "/system/vendor/cinder/wifi/\$f.tmp" "/system/vendor/cinder/wifi/\$f"
        echo "[swap] installed wifi/\$f"
    done
    rm -r /data/local/tmp/wifi.new 2>/dev/null
fi

#    the parts 4a2 staged.
for p in /data/local/tmp/parts.new/*; do
    [ -f "\$p" ] || continue
    f="\${p##*/}"
    W="/system/vendor/cinder/parts/\$f"
    mkdir -p /system/vendor/cinder/parts && chmod 755 /system/vendor/cinder/parts \\
        && cp "\$p" "\$W.tmp" && cmp "\$p" "\$W.tmp" && chmod 644 "\$W.tmp" && mv "\$W.tmp" "\$W" \\
        && echo "[swap] installed parts/\$f" \\
        || { rm "\$W.tmp" 2>/dev/null; echo "[swap] WARN: parts/\$f copy failed, skipped"; }
done
rm -r /data/local/tmp/parts.new 2>/dev/null || true

#    the preload component if --preload staged it. Everything it does is in that script, which has
#    its own host test; a failure in there leaves Sony's hagodaemon running and is not this
#    script's failure, so its status is not allowed to stop the swap.
if [ -f /data/local/tmp/cinder-preload.sh.new ]; then
    # A guard put on by hand before 2026-10-05 always ran the Home app backstop; the packaged one
    # runs it only where it was asked for. A player that had it keeps it.
    if [ -f /system/bin/cinder-guard.sh ] && ! grep -q backstop_on /system/bin/cinder-guard.sh 2>/dev/null; then
        mkdir -p /db/cinder-guard 2>/dev/null || true
        echo 1 > /db/cinder-guard/backstop_on 2>/dev/null && echo "[swap] guard: the Home app backstop was on before - kept on"
    fi
    sh /data/local/tmp/cinder-preload.sh.new install /data/local/tmp/cinder-hagowrap.new \\
        /data/local/tmp/libcinder_mono.so.new /data/local/tmp/cinder-guard.sh.new 2>&1 \\
        | while read -r line; do echo "[swap] \$line"; done
    cp /data/local/tmp/cinder-preload.sh.new "\$HELPERS_DIR/cinder-preload.sh.tmp" \\
        && chmod 755 "\$HELPERS_DIR/cinder-preload.sh.tmp" \\
        && mv "\$HELPERS_DIR/cinder-preload.sh.tmp" "\$HELPERS_DIR/cinder-preload.sh" || true
    # The AVRCP watcher (src/cinder-btwatch.c), loaded by the wrapper as BtCommonService.2.so.
    if grep -q cinder-hagowrap /system/vendor/sony/bin/hagodaemon 2>/dev/null && [ -s /data/local/tmp/libcinder_btwatch.so.new ]; then
        mkdir -p /system/vendor/cinder/lib/preload 2>/dev/null
        W=/system/vendor/cinder/lib/preload/BtCommonService.2.so
        cp /data/local/tmp/libcinder_btwatch.so.new "\$W.tmp" && cmp /data/local/tmp/libcinder_btwatch.so.new "\$W.tmp" \
            && chmod 644 "\$W.tmp" && mv "\$W.tmp" "\$W" && echo "[swap] installed the AVRCP watcher" \
            || { rm "\$W.tmp" 2>/dev/null; echo "[swap] WARN: AVRCP watcher copy mismatch, skipped"; }
    fi
    # The Bluetooth route hold for Cinder's own stack (src/cinder-pathwatch.c), as PathMgrServiceFw.so.
    if grep -q cinder-hagowrap /system/vendor/sony/bin/hagodaemon 2>/dev/null && [ -s /data/local/tmp/libcinder_pathwatch.so.new ]; then
        W=/system/vendor/cinder/lib/preload/PathMgrServiceFw.so
        cp /data/local/tmp/libcinder_pathwatch.so.new "\$W.tmp" && cmp /data/local/tmp/libcinder_pathwatch.so.new "\$W.tmp" \
            && chmod 644 "\$W.tmp" && mv "\$W.tmp" "\$W" && echo "[swap] installed the Bluetooth route hold" \
            || { rm "\$W.tmp" 2>/dev/null; echo "[swap] WARN: route hold copy mismatch, skipped"; }
    fi
    # AAC over Bluetooth (cinder-aac/), only where the installer put it (bt-aac), this updates it.
    W=/system/vendor/cinder/lib/preload/BtCommonService.so
    if [ -s "\$W" ] && [ -s /data/local/tmp/libcinder_aac.so.new ]; then
        cp /data/local/tmp/libcinder_aac.so.new "\$W.tmp" && cmp /data/local/tmp/libcinder_aac.so.new "\$W.tmp" \
            && chmod 644 "\$W.tmp" && mv "\$W.tmp" "\$W" && echo "[swap] updated the AAC library" \
            || { rm "\$W.tmp" 2>/dev/null; echo "[swap] WARN: AAC library copy mismatch, skipped"; }
    fi
    for h in cinder-preload.sh cinder-hagowrap libcinder_mono.so cinder-guard.sh libcinder_btwatch.so libcinder_pathwatch.so libcinder_aac.so; do
        rm "/data/local/tmp/\$h.new" 2>/dev/null || true
    done
fi

#    the fast-boot component if --fast-boot staged it (deploy/cinder-fastboot.sh, the same script
#    the .UPG installer runs). Its failures leave Sony's script in place and do not stop the swap.
if [ -f /data/local/tmp/cinder-fastboot.sh.new ]; then
    sh /data/local/tmp/cinder-fastboot.sh.new install 2>&1 | while read -r line; do echo "[swap] \$line"; done
    cp /data/local/tmp/cinder-fastboot.sh.new "\$HELPERS_DIR/cinder-fastboot.sh.tmp" \\
        && chmod 755 "\$HELPERS_DIR/cinder-fastboot.sh.tmp" \\
        && mv "\$HELPERS_DIR/cinder-fastboot.sh.tmp" "\$HELPERS_DIR/cinder-fastboot.sh" || true
    rm /data/local/tmp/cinder-fastboot.sh.new 2>/dev/null || true
fi

# 3b. install the LAUNCHER, still in the calm phase — before anything is killed.
#
# The launcher is the recovery ladder, so this is the most dangerous single write this script
# makes: a launcher that cannot exec leaves a device that boots to nothing. Three things keep
# that safe. The host verified the file before it was pushed (shebang, exec line, shell syntax).
# The old launcher is copied to /data first, so --rollback can put it back. And the new one is
# written to a .tmp, byte-compared, and only then moved into place, so an interrupted copy can
# never be the file appmgr execs.
#
# A failure here is NOT fatal to the install. The old launcher is left exactly as it was, which is
# the state the device has been booting from all along; the binary swap below still runs. Being
# stale is a much smaller problem than being broken.
if [ -f "\$LAUNCHER_STAGE" ]; then
    if [ -f "\$LAUNCHER_PATH" ]; then
        cp "\$LAUNCHER_PATH" "\$LAUNCHER_BACKUP" 2>/dev/null && \
            echo "[swap] backed up launcher -> \$LAUNCHER_BACKUP"
    fi
    cp "\$LAUNCHER_STAGE" "\$LAUNCHER_PATH.tmp" 2>/dev/null
    if cmp "\$LAUNCHER_STAGE" "\$LAUNCHER_PATH.tmp" 2>/dev/null; then
        chmod 0755 "\$LAUNCHER_PATH.tmp"
        mv "\$LAUNCHER_PATH.tmp" "\$LAUNCHER_PATH"
        echo "[swap] installed launcher: \$LAUNCHER_PATH"
    else
        # No -f on this device's rm; it parses the flag as a filename and fails.
        rm "\$LAUNCHER_PATH.tmp" 2>/dev/null
        echo "[swap] WARN: launcher copy mismatch — KEEPING the existing launcher"
    fi
    rm "\$LAUNCHER_STAGE" 2>/dev/null
fi


# 3c. copy the new binary beside the old one and compare them, while the app still runs: a full
#     /system then costs nothing.
echo "[swap] staging \$STAGE -> \$INSTALL_PATH.tmp"
cp "\$STAGE" "\$INSTALL_PATH.tmp" || true   # the cmp decides, and cleans up
if ! cmp "\$STAGE" "\$INSTALL_PATH.tmp"; then
    rm "\$INSTALL_PATH.tmp" "\$NORESPAWN" 2>/dev/null
    mount -o remount,ro /system 2>/dev/null || true
    echo "[swap] FAIL: staged copy mismatch"
    exit 1
fi
chmod 755 "\$INSTALL_PATH.tmp"

# 4. kill cinder-home (launcher stays alive; appmgr won't reboot)
#
# THERE IS NO 'pidof' ON THIS DEVICE. It printed "pidof: not found" and every check below then
# read as "not running", so on 2026-08-18 the swap replaced the binary UNDER the live process and
# reported success — the file changed, /proc/<pid>/exe went '(deleted)', and the old code kept
# running until a reboot. Find the pid from ps instead, and match the full install path so a
# grep of this script's own command line cannot match.
cinder_pid() { ps 2>/dev/null | grep "\$INSTALL_PATH" | grep -v grep | awk '{print \$2}' | head -1; }
PID=\$(cinder_pid)
if [ -n "\$PID" ]; then
    echo "[swap] killing cinder-home (pid \$PID)"
    kill \$PID 2>/dev/null || true
    for i in 1 2 3 4 5 6 7 8 9 10; do
        [ -z "\$(cinder_pid)" ] && break
        sleep 1
    done
    if [ -n "\$(cinder_pid)" ]; then
        echo "[swap] WARN: still alive after 10s, sending KILL"
        kill -9 \$(cinder_pid) 2>/dev/null || true
        sleep 1
    fi
else
    echo "[swap] cinder-home not running (ok)"
fi

# 5. the swap itself: 3c copied and compared it
mv "\$INSTALL_PATH.tmp" "\$INSTALL_PATH"
echo "[swap] installed: \$INSTALL_PATH"

# 7. cleanup + remount ro + reboot
rm "\$STAGE" "\$NORESPAWN" 2>/dev/null
sync
mount -o remount,ro /system 2>/dev/null || true
echo "[swap] done — rebooting"
sync
reboot
SWAPEOF
}

# ─── rollback mode ─────────────────────────────────────────────────────────
if [ "$MODE" = "rollback" ]; then
    require_adb
    info "rolling back to $BACKUP"
    on_player "[ -f $BACKUP ]" \
        || die "no rollback binary at $BACKUP (nothing to roll back to — run a normal install first)"
    # Roll the LAUNCHER back too, when there is one to roll back to. A rollback is what you reach
    # for when the last install made the device worse, and since that install now also replaces the
    # recovery ladder, leaving the new ladder in place would undo half of what was asked for.
    # Staging the backup where the swap script already looks keeps this to one code path.
    if on_player "[ -f $LAUNCHER_BACKUP ]"; then
        adb shell "cp $LAUNCHER_BACKUP $LAUNCHER_STAGE" 2>/dev/null \
            && info "staged the previous launcher for rollback"
    else
        info "no previous launcher at $LAUNCHER_BACKUP — leaving the installed one alone"
    fi
    SWAP_SCRIPT="$(mktemp)"
    make_swap_script "$BACKUP" > "$SWAP_SCRIPT"
    push "$SWAP_SCRIPT" /data/local/tmp/_cinder_swap.sh
    adb shell "chmod 755 /data/local/tmp/_cinder_swap.sh"
    rm -f "$SWAP_SCRIPT"
    run_swap || die "rollback swap failed (see above)"
    ok "rollback complete — device rebooting to previous binary"
    exit 0
fi

# ─── install mode (default) ────────────────────────────────────────────────
# 1. build (unless --no-build)
if [ "$DO_BUILD" = 1 ]; then
    info "building cinder-home ($CHANNEL channel)…"
    bash "$REPO/cinder-home/build.sh" "$CHANNEL" || die "build failed"
fi

[ -f "$BIN" ] || die "binary not found: $BIN (did the build succeed?)"
BIN_SIZE="$(stat -c %s "$BIN")"
info "binary: $BIN ($BIN_SIZE bytes)"

# 2. device + first-install check
require_adb
info "device: $(adb shell getprop ro.product.model 2>/dev/null | tr -d '\r')"
on_player "[ -f $INSTALL_PATH ]" \
    || die "cinder-home is NOT installed at $INSTALL_PATH.
This script can only UPDATE an existing install (adb only exists once the
dev channel is running). For the one-time first install, put the device in
MSC mode and run:  sudo tools/flash.sh install
An install from before 2026-10-24 lives in /system/vendor/unknown321: install
the .UPG once, and it moves itself to /system/vendor/cinder."

# 2b. /data headroom. The staged binary and the rollback copy both land on /data (35 MB), and a
# full /data makes the launcher's own state write fail, which is an escape to stock. The rollback
# copy replaces the one already there, so that one's size counts as free. Floor: 1 MB left over.
DATA_FLOOR_KB=1024
read -r FREE_KB OLD_KB CUR_KB <<<"$(adb shell "/xbin/busybox df -k /data | /xbin/busybox awk 'END{print \$4}'; /xbin/busybox stat -c %s $BACKUP 2>/dev/null || echo 0; /xbin/busybox stat -c %s $INSTALL_PATH" 2>/dev/null | tr -d '\r' | tr '\n' ' ')"
case "$FREE_KB$OLD_KB$CUR_KB" in ''|*[!0-9]*) die "could not read /data free space from the player (got '$FREE_KB' '$OLD_KB' '$CUR_KB')";; esac
NEED_KB=$(( BIN_SIZE / 1024 + CUR_KB / 1024 - OLD_KB / 1024 + DATA_FLOOR_KB ))
[ "$FREE_KB" -ge "$NEED_KB" ] || die "/data has $FREE_KB kB free and this install needs $NEED_KB kB.
Rollback copies made by hand are the usual cause:  adb shell ls -la /data/cinder/
Remove the ones you no longer want (*.prev), then run this again."
ok "/data: $FREE_KB kB free, $NEED_KB kB needed"

# 3. push binary to /data/local/tmp (ext4, safe from MSC mode)
info "pushing binary to $STAGE…"
push "$BIN" "$STAGE"
ok "pushed $BIN_SIZE bytes"

# 3b. push the LAUNCHER — always, not behind --full.
#
# The launcher is the recovery ladder; it must never be older than the app it supervises (see the
# comment on LAUNCHER_SRC). Extracted and fully verified on the host first, so a bad extraction
# fails here — with the device untouched — rather than on /system.
# Deliberately NOT cleaned up via `trap ... EXIT`: step 5b installs the trap that restores rung 0
# (the cable-at-boot escape), and a second EXIT trap replaces the first rather than adding to it.
# Losing that restore would leave the device's strongest escape disarmed. The file is removed
# inline below instead.
LAUNCHER_TMP="$(mktemp)"
extract_launcher "$LAUNCHER_TMP"
verify_launcher  "$LAUNCHER_TMP"
LAUNCHER_MD5="$(md5sum "$LAUNCHER_TMP" | awk '{print $1}')"
DEV_LAUNCHER_MD5="$(adb shell "md5sum $LAUNCHER_PATH 2>/dev/null" 2>/dev/null | awk '{print $1}' | tr -d '\r')"
if [ "$LAUNCHER_MD5" = "$DEV_LAUNCHER_MD5" ]; then
    info "launcher: already current on device ($LAUNCHER_MD5) — will re-verify, not rewrite"
else
    info "launcher: device has ${DEV_LAUNCHER_MD5:-none}, repo has $LAUNCHER_MD5 — updating"
fi
info "pushing launcher to $LAUNCHER_STAGE…"
push "$LAUNCHER_TMP" "$LAUNCHER_STAGE"
ok "pushed launcher ($(wc -l < "$LAUNCHER_TMP") lines)"
rm -f "$LAUNCHER_TMP"

# 4. push helpers if --full
if [ "$FULL" = 1 ]; then
    info "pushing setuid helpers (--full)…"
    for h in cinder-umount cinder-power cinder-msc cinder-clock cinder-fm cinder-voltable cinder-battery cinder-wifi; do
        if [ -f "$DIST/$h" ]; then
            push "$DIST/$h" "/data/local/tmp/$h.new"
            ok "  staged $h"
        fi
    done
fi

# 4a. the Wi-Fi component's files, if the player has it (the installer's Device ▸ Wi-Fi): only
#     those that differ from the player's copy, as most are megabytes that rarely change and /data
#     is 35 MB. cinder-wifi itself goes with the helpers above.
if [ "$FULL" = 1 ] && adb shell "[ -f /system/vendor/cinder/wifi/wlan_mt.ko ] && echo y" 2>/dev/null | grep -q y; then
    info "checking the Wi-Fi files (--full)…"
    adb shell "rm -r /data/local/tmp/wifi.new 2>/dev/null; mkdir /data/local/tmp/wifi.new" >/dev/null
    for src in "$DIST"/wifi-*; do
        f="${src##*/wifi-}"
        [ "$f" = cinder_radio.txt ] && continue   # the starter station list lives in /contents
        here="$(md5sum "$src" | cut -d' ' -f1)"
        there="$(adb shell "md5sum /system/vendor/cinder/wifi/$f 2>/dev/null" | cut -d' ' -f1 | tr -d '\r')"
        [ -n "$there" ] || continue   # not on the player: an optional file it never had (the .UPG adds those)
        [ "$here" = "$there" ] && continue
        free_kb="$(adb shell "/xbin/busybox df -k /data | /xbin/busybox awk 'END{print \$4}'" | tr -d '\r')"
        [ "$(( $(stat -c %s "$src") / 1024 + DATA_FLOOR_KB ))" -le "${free_kb:-0}" ] || die "wifi/$f needs \
$(( $(stat -c %s "$src") / 1024 )) kB on /data and $free_kb kB is free. Free space (adb shell ls -la /data/cinder/),
or install the .UPG, which carries the Wi-Fi files itself."
        push "$src" "/data/local/tmp/wifi.new/$f"
        ok "  staged wifi/$f"
    done
elif [ "$FULL" = 1 ]; then
    adb shell "rm -r /data/local/tmp/wifi.new 2>/dev/null; rm /data/local/tmp/cinder-wifi.new 2>/dev/null" >/dev/null || true
fi

# 4a2. the parts (deploy/parts.list: languages' words and fonts). The app refuses another version's
#     file, so every install brings the ones on the player up to date, and adds those ticked in its
#     cinder_components.conf (a box it does not name has parts.list's default). Only files that
#     differ are pushed.
adb shell "rm -r /data/local/tmp/parts.new 2>/dev/null; mkdir /data/local/tmp/parts.new" >/dev/null
if [ -f "$DIST/cinder-parts.list" ]; then
    CONF="$(adb shell "cat /contents/cinder_components.conf 2>/dev/null" 2>/dev/null | tr -d '\r' || true)"
    while read -r f ids <&3; do
        case "$f" in ''|'#'*) continue ;; esac
        want=0
        if on_player "[ -f /system/vendor/cinder/parts/$f ]"; then want=1; fi
        for id in $ids; do
            var="CINDER_$(printf %s "${id%=*}" | tr 'a-z' 'A-Z' | tr '-' '_')"
            if grep -qx "$var=1" <<<"$CONF"; then want=1; fi
            if [[ $id == *=1 ]] && ! grep -qx "$var=0" <<<"$CONF"; then want=1; fi
        done
        [ "$want" = 1 ] || continue
        src="$DIST/cinder-part-$f"
        [ -f "$src" ] || die "$src is missing — build first (cinder-home/build.sh $CHANNEL)"
        there="$(adb shell "md5sum /system/vendor/cinder/parts/$f 2>/dev/null" | cut -d' ' -f1 | tr -d '\r')"
        [ "$(md5sum "$src" | cut -d' ' -f1)" = "$there" ] && continue
        push "$src" "/data/local/tmp/parts.new/$f"
        ok "  staged parts/$f"
    done 3< "$DIST/cinder-parts.list"
else
    warn "no $DIST/cinder-parts.list (an old build): the parts on the player are left as they are"
fi

# 4b. the `preload` component if --preload. Staged under .new names; the swap script hands them
#     to deploy/cinder-preload.sh, the same script the .UPG installer runs, while /system is rw.
if [ "$PRELOAD" = 1 ]; then
    info "pushing the preload component (--preload)…"
    for h in cinder-preload.sh cinder-hagowrap cinder-guard.sh libcinder_mono.so libcinder_btwatch.so libcinder_pathwatch.so libcinder_aac.so; do
        [ -f "$DIST/$h" ] || die "$DIST/$h is missing — build first (cinder-home/build.sh $CHANNEL)"
        push "$DIST/$h" "/data/local/tmp/$h.new"
        ok "  staged $h"
    done
fi

# 4c. the `fast-boot` component if --fast-boot, staged the same way.
if [ "$FASTBOOT" = 1 ]; then
    [ -f "$DIST/cinder-fastboot.sh" ] || die "$DIST/cinder-fastboot.sh is missing — build first (cinder-home/build.sh $CHANNEL)"
    push "$DIST/cinder-fastboot.sh" /data/local/tmp/cinder-fastboot.sh.new
    ok "  staged cinder-fastboot.sh"
fi

# 5. upload + run the swap script
SWAP_SCRIPT="$(mktemp)"
make_swap_script "$STAGE" > "$SWAP_SCRIPT"
# SANITY-GATE THE GENERATED SCRIPT. The heredoc that builds it is unquoted, so anything unescaped
# in it — including in a COMMENT — is executed on the HOST at generation time and its output is
# spliced into the script body. That happened twice on 2026-08-18 and both times the result still
# ran, still reported success, and silently skipped five of six helpers. A splice is easy to spot
# even when the cause is not: real lines here never start with a directory listing.
if grep -qE '^(total [0-9]+|[-dlbcps][rwxsStT-]{9}[ .])' "$SWAP_SCRIPT"; then
    say ""
    grep -nE '^(total [0-9]+|[-dlbcps][rwxsStT-]{9}[ .])' "$SWAP_SCRIPT" | head -3
    rm -f "$SWAP_SCRIPT"
    die "generated swap script contains spliced command output — an unescaped \$( ) or backtick in make_swap_script"
fi
if ! sh -n "$SWAP_SCRIPT" 2>/dev/null; then
    rm -f "$SWAP_SCRIPT"
    die "generated swap script is not valid sh"
fi
info "uploading swap script…"
push "$SWAP_SCRIPT" /data/local/tmp/_cinder_swap.sh
adb shell "chmod 755 /data/local/tmp/_cinder_swap.sh"
rm -f "$SWAP_SCRIPT"

# 5b. Let the cable through for exactly one boot.
#
# The launcher treats ANY cable at boot as the escape to stock (`usb_connected` reads
# android_usb/state and power_supply/usb/{online,present} — there is no adb-vs-charging
# distinction). So a flash over adb would reboot straight into the Sony player every time, which is
# useless for verifying the thing you just installed.
#
# Since 2026-09-14 this writes the installer's one-shot pass instead of borrowing the persistent
# opt-out. The LAUNCHER deletes $CABLE_PASS on the boot it covers, so the escape comes back even if
# this script is killed or the device never returns to adb — the two ways the old loan was left
# outstanding. The trap below still checks on the next adb contact and removes the legacy
# cable_escape_off as well, because a flash always gives rung 0 back. The power-key escape and
# rung 1 (the bad-boot counter, MAXBAD=4) cover the one boot regardless.
CABLE_PASS=/data/cinder/cable_pass_once
CABLE_FLAG=/data/cinder/cable_escape_off
restore_cable_escape() {
    adb wait-for-device >/dev/null 2>&1 || return 0
    adb shell "rm $CABLE_PASS 2>/dev/null; rm $CABLE_FLAG 2>/dev/null; sync" >/dev/null 2>&1 || true
    if adb shell "[ -e $CABLE_PASS ] || [ -e $CABLE_FLAG ] && echo set" 2>/dev/null | grep -q set; then
        warn "could NOT remove $CABLE_PASS or $CABLE_FLAG — rung 0 may still be off, remove them by hand"
    else
        ok "rung 0 restored (cable-at-boot -> stock is armed again)"
    fi
}
# --keep-escape: the two checks that come before any reboot of a player someone is using. A latched
# bootcount boots to stock, and a reboot mid-scan corrupts /db/MTPDB.dat (0 tracks). Before the trap
# below is set: a refusal must leave the player as it was, and the trap would remove the owner's
# cable_escape_off, so the next restart with the cable in went to stock (12-24).
if [ "$KEEP_ESCAPE" = 1 ]; then
    BC="$(adb shell 'cat /data/cinder/bootcount 2>/dev/null' | tr -d '\r')"
    [ -z "$BC" ] || [ "$BC" = 0 ] || die "bootcount reads $BC, not 0 — the reboot would land on stock; look first"
    if adb shell 'tail -n 40 /contents/cinderhome.log' 2>/dev/null | grep -a 'rescan:' | tail -1 | grep -qv 'finished\|stopped\|spent'; then
        die "a library rescan campaign looks active (last rescan: line) — wait for it to finish"
    fi
fi
# INT and TERM as well as EXIT: an untrapped SIGTERM kills the shell WITHOUT running an EXIT trap,
# and that is exactly what happened on 2026-08-18 — the run was terminated while waiting for the
# device and left rung 0 borrowed until the next session noticed. The escape must survive this
# script being killed, or it is not much of an escape.
trap 'restore_cable_escape; exit 143' INT TERM
trap restore_cable_escape EXIT
info "cable pass: the next boot ignores the cable once (the launcher spends it)…"
adb shell "echo 1 > $CABLE_PASS; sync" >/dev/null 2>&1 || warn "could not set $CABLE_PASS — this boot will land on STOCK if a cable is attached"

info "running swap on device…"
run_swap || die "swap failed (see above — rollback with: $0 --rollback)"

# device reboots here, adb connection drops — that's expected
info "waiting for the device to come back…"
# Wait for it to go first: Sony's shutdown takes ~10 s, and until then wait-for-device returns at
# once, so the rung-0 restore below ran on the OLD boot and removed the cable pass before the
# reboot it was for (11-10). With the cable in, that boot lands on stock.
timeout 120 adb wait-for-disconnect >/dev/null 2>&1 || warn "the device did not drop off adb within 2 minutes"
if adb wait-for-device >/dev/null 2>&1; then
    # Give rung 0 back FIRST, before any deeper verification: if the new build is going to misbehave
    # this is the moment you most want the escape armed, not the moment after a health check that
    # might itself hang.
    restore_cable_escape
    trap - EXIT
    if [ "$KEEP_ESCAPE" = 1 ]; then
        # Retried and read back: adb drops for a moment just after boot, and one failed write (11-23)
        # left the escape lifted until it was put back by hand.
        put=0
        for _ in 1 2 3 4 5; do
            adb wait-for-device >/dev/null 2>&1
            adb shell "echo 1 > $CABLE_FLAG; chown system:system $CABLE_FLAG; chmod 644 $CABLE_FLAG; sync" >/dev/null 2>&1
            if [ "$(adb shell cat $CABLE_FLAG 2>/dev/null | tr -d '\r')" = 1 ]; then put=1; break; fi
            sleep 2
        done
        if [ "$put" = 1 ]; then ok "cable_escape_off put back (--keep-escape)"
        else warn "could not put $CABLE_FLAG back — do it by hand"; fi
    fi
    # `|| true`: adb is often back before the launcher has started the app, the grep then matches
    # nothing, and under `set -euo pipefail` that ended the script with rc=1 and no message after a
    # good install (2026-09-16). "Not seen yet" is the warning below, not a failure.
    PID_BACK="$(adb shell 'ps 2>/dev/null | grep /system/vendor/cinder/bin/cinder-home | grep -v grep | awk "{print \$2}" | head -1' 2>/dev/null | tr -d '\r' || true)"
    want="$(md5sum "$BIN" | cut -d' ' -f1)"
    # No answer is adb dropping again, not a different file: it failed a good install on 12-22.
    got=
    for _ in 1 2 3 4 5; do
        adb wait-for-device >/dev/null 2>&1 || true
        got="$(adb shell "md5sum $INSTALL_PATH" 2>/dev/null | cut -d' ' -f1 | tr -d '\r' || true)"
        [ -z "$got" ] || break
        sleep 2
    done
    [ -n "$got" ] || die "the player did not answer, so the installed file is not checked — look with: $0 --status"
    [ "$got" = "$want" ] || die "the player has a different cinder-home ($got, wanted $want) — run this again"
    if [ -n "$PID_BACK" ]; then ok "cinder-home running (pid $PID_BACK)"
    else warn "cinder-home not seen yet — check: $0 --status"; fi
else
    warn "device did not come back on adb; rung 0 may still be borrowed — check by hand"
fi
ok "install complete"
say ""
say "  next:"
say "    $0 --status       check first-boot health"
say "    $0 --logs         tail the boot log"
say "    $0 --rollback     restore the previous binary if this one's bad"
