#!/usr/bin/env bash
# Functional test for the generated cinderhome-launch.sh. Extracts the launcher out of the
# installer heredoc, rewrites its absolute paths into a sandbox, and drives each recovery path.
set -u
SP="${TMPDIR:-/tmp}/cinder_launcher_test.$$"; mkdir -p "$SP"; trap 'rm -rf "$SP"' EXIT
SRC="$(cd "$(dirname "$0")/.." && pwd)/deploy/install_cinderhome.sh"
PASS=0; FAIL=0

build_launcher() {   # $1 = sandbox root
  local R="$1"
  awk "/<<'LAUNCH_EOF'/{f=1;next} /^LAUNCH_EOF\$/{f=0} f" "$SRC" \
  | sed -e "s#/data/cinder#$R/data/cinder#g" \
        -e "s#/contents#$R/contents#g" \
        -e "s#/proc/mounts#$R/proc/mounts#g" \
        -e "s#/sys/class#$R/sys/class#g" \
        -e "s#/xbin/busybox dmesg#cat $R/proc/klog#" \
        -e "s#|| dmesg 2>/dev/null#|| true#" \
        -e "s#/system/vendor/sony/bin/HgrmMediaPlayerApp#$R/stock#g" \
        -e "s#/system/vendor/cinder/bin/cinder-home#$R/cinder#g" \
        -e "s#/system/vendor/cinder/bin/cinder-voltable#$R/voltable#g" \
        -e "s#/system/usr/share/audio_dac#$R/audio_dac#g" \
        -e "s#/system/vendor/cinder/audio_dac#$R/cinder_dac#g" \
        -e "s#^sleep 3\$#sleep 0#" -e "s#    sleep 3\$#    sleep 0#" \
        -e "s#^    sleep 1\$#    sleep 0#" \
        -e "s#^\( *\)sync\$#\1true#" -e "s#; sync#; true#g" \
        -e "s#^RESPAWN_HEALTHY_S=30#RESPAWN_HEALTHY_S=2#" \
        -e "s#^RESPAWN_MAX_TOTAL=10#RESPAWN_MAX_TOTAL=4#" \
  > "$R/launch.sh"
  chmod +x "$R/launch.sh"
}

# ── crash-supervisor stubs ────────────────────────────────────────────────────────────────────
# Each records its own invocation count in $R/runs so a scenario can assert how many times the
# launcher actually started cinder-home — the whole point of the supervisor is invisible otherwise.
# The first line is the `--stock-eq` helper (the launcher's EQ hand-back): counted on its own in
# $R/eqruns, never as a run of the app. EQ_HANG=1 in the sandbox makes it hang, as a wedged sound
# service would.
EQ_STUB='[ "$1" = --stock-eq ] && { echo x >> "%s/eqruns"; [ -f "%s/eqhang" ] && sleep 20; exit 0; }\n'
stub_head() { printf '#!/bin/sh\n'"$EQ_STUB"'echo CINDER\nn=$(cat "%s/runs" 2>/dev/null)\ncase "$n" in ""|*[!0-9]*) n=0;; esac\nn=$((n+1)); echo "$n" > "%s/runs"\n' "$1" "$1" "$1" "$1"; }
# $1=R $2=exit code $3=seconds to run first
stub_always()       { { stub_head "$1"; printf 'sleep %s\nexit %s\n' "$3" "$2"; } > "$1/cinder"; chmod +x "$1/cinder"; }
# $1=R $2=exit code $3=how many of the first runs die that way (the rest run 3 s and exit 0)
stub_crash_then_ok(){ { stub_head "$1"; printf '[ "$n" -le %s ] && exit %s\nsleep 3\nexit 0\n' "$3" "$2"; } > "$1/cinder"; chmod +x "$1/cinder"; }
# dies AND removes itself — the hot-swap-lands-mid-session case
stub_vanish()       { { stub_head "$1"; printf 'rm -f "%s/cinder"\nexit 139\n' "$1"; } > "$1/cinder"; chmod +x "$1/cinder"; }
runs_of() { cat "$1/runs" 2>/dev/null || echo 0; }
check() {  # $1 label $2 got $3 want
  if [ "$2" = "$3" ]; then printf '  ok    %-46s -> %s\n' "$1" "$2"; PASS=$((PASS+1))
  else printf '  FAIL  %-46s -> %s (want %s)\n' "$1" "$2" "$3"; FAIL=$((FAIL+1)); fi
}

# $1 name, $2 expected (cinder|stock), rest: setup commands run with $R set
scenario() {
  local name="$1" want="$2"; shift 2
  local R; R="$(mktemp -d "$SP/lt.XXXXXX")"
  mkdir -p "$R/data/cinder" "$R/contents" "$R/proc" "$R/sys/class/android_usb/android0" \
           "$R/sys/class/power_supply/usb"
  printf '#!/bin/sh\necho STOCK\n'  > "$R/stock";  chmod +x "$R/stock"
  printf '#!/bin/sh\n'"$EQ_STUB"'echo CINDER\n' "$R" "$R" > "$R/cinder"; chmod +x "$R/cinder"
  printf 'rootfs / rootfs rw 0 0\n/emmc@contents %s/contents vfat rw 0 0\n' "$R" > "$R/proc/mounts"
  echo DISCONNECTED > "$R/sys/class/android_usb/android0/state"
  echo 0            > "$R/sys/class/power_supply/usb/online"
  ( export R; eval "$*" )          # scenario-specific setup
  build_launcher "$R"
  # cinder's stdout is redirected into the log by design and the supervisor logs to BOTH, so
  # gather everything and look for the markers rather than trusting the last line of one stream.
  # STOCK wins when both appear: handing over to the Sony player is terminal, and with the
  # supervisor a scenario can legitimately run cinder several times before getting there.
  local all
  # A scenario that leaves $R/prelaunch.sh runs in a user+mount namespace with it sourced first:
  # the way to hand the launcher a filesystem that is really full (#46).
  if [ -f "$R/prelaunch.sh" ]; then
    all="$(unshare -rm sh -c "R='$R'; . '$R/prelaunch.sh'; sh '$R/launch.sh' 2>/dev/null
            cat '$R/contents/cinderhome.log' '$R/data/cinder/cinderhome.log' 2>/dev/null")"
  else
  all="$( { sh "$R/launch.sh" 2>/dev/null
            cat "$R/contents/cinderhome.log" "$R/data/cinder/cinderhome.log" 2>/dev/null; } )"
  fi
  local got=none
  case "$all" in *CINDER*) got=cinder;; esac
  case "$all" in *STOCK*)  got=stock;;  esac
  if [ "$got" = "$want" ]; then
    printf '  ok    %-46s -> %s\n' "$name" "$got"; PASS=$((PASS+1))
  else
    printf '  FAIL  %-46s -> %s (want %s)\n' "$name" "$got" "$want"; FAIL=$((FAIL+1))
  fi
  # export the sandbox for post-checks
  LAST_R="$R"
}

echo "launcher recovery matrix:"

scenario "healthy boot, no cable"                 cinder ':'
scenario "cable at boot (the fs-free escape)"     stock  'echo CONFIGURED > $R/sys/class/android_usb/android0/state'
scenario "cable + /data opt-out"                  cinder 'echo CONFIGURED > $R/sys/class/android_usb/android0/state; : > $R/data/cinder/cable_escape_off'
scenario "cable + /contents opt-out"              cinder 'echo CONFIGURED > $R/sys/class/android_usb/android0/state; : > $R/contents/cinderhome_cable_off'
scenario "power_supply online only"               stock  'echo 1 > $R/sys/class/power_supply/usb/online'

# The power-key escape (2026-09-11). $R/proc/klog stands in for dmesg, and every line below was
# copied from the device. BOOT is what a power-on logs before anyone presses anything: the PMIC's
# one report of the key at ~0.43 s, before the input device exists, and the release of that press.
# The first fixture here was INVENTED — a "Release pwrkey" line at 6.2 s, which the kernel never
# prints — and the escape it passed never fired on hardware. Exported because the scenarios reach
# these through `eval` — shellcheck cannot see that use.
export BOOT='<5>[    0.434804] (1)[28:pmic_thread_kth][Power/PMIC] [pwrkey_int_handler] Press pwrkey
<4>[    0.434815] (1)[28:pmic_thread_kth]kpd: Power Key generate, pressed=1
<4>[    0.434824] (1)[28:pmic_thread_kth]KPD input device not ready
<4>[    0.871671] (0)[28:pmic_thread_kth]kpd: Power Key generate, pressed=0
<4>[    0.871690] (0)[28:pmic_thread_kth]kpd: (released) HW keycode =116 using PMIC'
KPD() { printf '<4>[ %11s] (0)[28:pmic_thread_kth]kpd: Power Key generate, pressed=%s\n' "$1" "$2"; }
HWK() { printf '<4>[ %11s] (0)[28:pmic_thread_kth]kpd: (%s) HW keycode =116 using PMIC\n' "$1" "$2"; }
scenario "power pressed in the logo (21:20 boot)"   stock  '{ echo "$BOOT"; KPD 3.576327 1; HWK 3.576368 pressed; KPD 4.284579 0; } > $R/proc/klog'
scenario "power-on press only (a normal boot)"      cinder 'echo "$BOOT" > $R/proc/klog'
scenario "long hold to power on: late release"      cinder '{ KPD 0.434815 1; KPD 5.200000 0; HWK 5.200030 released; } > $R/proc/klog'
scenario "a press just under the threshold"         cinder '{ echo "$BOOT"; KPD 1.912000 1; } > $R/proc/klog'
scenario "busybox log with no <n> level prefix"     stock  '{ echo "$BOOT"; KPD 3.576327 1; } | sed "s/^<[0-9]>//" > $R/proc/klog'
scenario "only the HW keycode line"                 stock  '{ echo "$BOOT"; HWK 6.201337 pressed; } > $R/proc/klog'
scenario "kernel log with no timestamps"            cinder 'printf "(0)[28:pmic_thread_kth]kpd: Power Key generate, pressed=1\n" > $R/proc/klog'
scenario "power escape ignores the cable opt-out"   stock  ': > $R/data/cinder/cable_escape_off; { echo "$BOOT"; KPD 12.000001 1; } > $R/proc/klog'
scenario "late pwrkey_int_handler line: no count"   cinder '{ echo "$BOOT"; printf "<5>[    6.201337] (0)[28:pmic_thread_kth][Power/PMIC] [pwrkey_int_handler] Release pwrkey\n"; } > $R/proc/klog'
# The post-install cable pass (2026-09-14). The installer says "do not unplug", so the first boot
# after an install always has a cable in, and rung 0 sent every one of them to stock.
# install_cinderhome.sh now leaves a one-shot pass on /data: spent on the next boot whatever
# happens, honoured only if the launcher could delete it, and never a reason to skip POWER.
CABLE='echo CONFIGURED > $R/sys/class/android_usb/android0/state'
pass_state() { [ -e "$1/data/cinder/cable_pass_once" ] && echo present || echo spent; }
scenario "cable + post-install pass -> cinder"       cinder "$CABLE"'; : > $R/data/cinder/cable_pass_once'
check "  the pass is spent" "$(pass_state "$LAST_R")" spent
check "  the log says the escape stood down" "$(grep -c 'cable escape stood down' "$LAST_R/contents/cinderhome.log")" 1
check "  the next cable boot escapes again" "$(sh "$LAST_R/launch.sh" 2>/dev/null | grep -c STOCK)" 1
check "  and does not claim a pass" "$(grep -c 'cable escape stood down' "$LAST_R/contents/cinderhome.log")" 1
scenario "pass with no cable is spent all the same"  cinder ': > $R/data/cinder/cable_pass_once'
check "  the pass is spent" "$(pass_state "$LAST_R")" spent
scenario "a pass on /contents grants nothing"        stock  "$CABLE"'; : > $R/contents/cable_pass_once'
scenario "a pass that cannot be deleted -> stock"    stock  "$CABLE"'; mkdir -p $R/data/cinder/cable_pass_once/x'

# EVERY ESCAPE SAYS SO (issue #16, 2026-09-21). Each rung hands over to Sony's app BEFORE the log is
# chosen, so until now a player that went to stock left nothing behind — the reporter had a clean
# install log, no cinderhome.log at all, and no adb on the stable channel to ask for more. These
# check the breadcrumb is written, on BOTH filesystems, for the rungs a user actually meets.
crumb() { grep -c "$2" "$1/contents/cinderhome.log" 2>/dev/null || echo 0; }
scenario "cable escape leaves a breadcrumb"          stock  "$CABLE"
check "  /contents says why"  "$(crumb "$LAST_R" 'USB cable was connected at boot')" 1
check "  /data says why too"  "$(grep -c 'USB cable was connected at boot' "$LAST_R/data/cinder/cinderhome.log")" 1
scenario "the off flag says why"                     stock  ': > $R/data/cinder/off'
check "  and names the flag"  "$(crumb "$LAST_R" 'is set (uninstalled, or a bad-boot revert)')" 1
scenario "a missing app says why"                    stock  'rm -f $R/cinder'
check "  and names the binary" "$(crumb "$LAST_R" 'is missing or not executable')" 1
scenario "POWER in the logo beats the pass"          stock  "$CABLE"'; : > $R/data/cinder/cable_pass_once; { echo "$BOOT"; KPD 3.576327 1; } > $R/proc/klog'
scenario "/contents NOT mounted (the brick)"      stock  'printf "rootfs / rootfs rw 0 0\n" > $R/proc/mounts'
# THE SAFETY NET CANNOT BE ARMED. Two ways of saying it, because one of them lies when the test
# runs as root: chmod 555 does not stop uid 0, so on a root shell the counter write SUCCEEDS, the
# launcher correctly starts cinder, and the case reports a failure that is about the tester rather
# than the launcher. (On the device the launcher runs as uid 100 and 555 does block it — which is
# why the case is kept rather than replaced.) The ENOTDIR variant blocks everyone, so it is the one
# that actually holds the launcher to account here.
if [ "$(id -u)" = 0 ]; then
  printf '  skip  %-46s -> chmod does not bind uid 0\n' "/data unwritable (as root)"
else
  scenario "/data unwritable -> no safety net"    stock  'chmod 555 $R/data/cinder'
fi
scenario "/data/cinder is a FILE -> no safety net" stock 'rm -rf $R/data/cinder; : > $R/data/cinder'
# #46: the album-cover cache filled /data, the counter could not be written, and every boot went to
# stock. The launcher now drops the cache (disposable) and asks again. A 256 KB tmpfs filled to the
# last block stands in for the 35 MB volume; it needs a user namespace, so it is skipped without one.
# shellcheck disable=SC2034  # read by the scenario commands below, which shellcheck cannot see into
FULL_DATA='mount -t tmpfs -o size=256k tmpfs "$R/data/cinder" || exit 1
mkdir "$R/data/cinder/artcache"
i=0; while dd if=/dev/zero of="$R/data/cinder/artcache/$i.t96" bs=27648 count=1 2>/dev/null; do i=$((i+1)); done
while dd if=/dev/zero of="$R/data/cinder/artcache/pad$i" bs=4096 count=1 2>/dev/null; do i=$((i+1)); done'
# shellcheck disable=SC2034
FULL_NO_CACHE='mount -t tmpfs -o size=256k tmpfs "$R/data/cinder" || exit 1
dd if=/dev/zero of="$R/data/cinder/fill" bs=4096 2>/dev/null; true'
if unshare -rm true 2>/dev/null; then
  scenario "/data full of covers -> cache dropped, runs" cinder 'printf "%s\n" "$FULL_DATA" > $R/prelaunch.sh'
  check "  and says why" "$(crumb "$LAST_R" 'removed the album-cover cache')" 1
  scenario "/data full, no cache to drop -> stock"   stock  'printf "%s\n" "$FULL_NO_CACHE" > $R/prelaunch.sh'
else
  printf '  skip  %-46s -> no user namespaces here\n' "/data full of covers"
fi
scenario "counter 2 of MAXBAD 4 -> still tries"    cinder 'echo 2 > $R/data/cinder/bootcount'
scenario "counter 4 hits MAXBAD -> latch"         stock  'echo 3 > $R/data/cinder/bootcount; touch -d "2020-01-01" $R/cinder 2>/dev/null'
scenario "already latched (off set)"              stock  ': > $R/data/cinder/off; touch -d "2020-01-01" $R/cinder'
scenario "MSC escape cinderhome_off"              stock  ': > $R/contents/cinderhome_off'
scenario "MSC cinderhome_clear un-latches"        cinder ': > $R/data/cinder/off; : > $R/data/cinder/DISABLED_badboot; echo 9 > $R/data/cinder/bootcount; : > $R/contents/cinderhome_clear; touch -d "2020-01-01" $R/cinder'
# A clear file that cannot be removed would clear the counter on every boot, so a build that never
# starts would be tried for ever.
scenario "clear file stuck -> the latch holds"    stock  ': > $R/data/cinder/off; : > $R/data/cinder/DISABLED_badboot; : > $R/contents/cinderhome_clear; touch -d "2020-01-01" $R/cinder; chmod 555 $R/contents'
chmod 755 "$LAST_R/contents"
scenario "self-heal: binary newer than latch"     cinder ': > $R/data/cinder/DISABLED_badboot; : > $R/data/cinder/off; touch -d "2020-01-01" $R/data/cinder/DISABLED_badboot $R/data/cinder/off'
scenario "binary missing"                         stock  'rm -f $R/cinder'
scenario "garbage counter treated as 0"           cinder 'printf "\x00\xff junk" > $R/data/cinder/bootcount'
# One-shot "Boot to stock", armed from Cinder's Settings row. Fires once, from either filesystem,
# and must NOT spend a bad-boot life (it is a deliberate choice, not a failed boot).
scenario "one-shot boot-to-stock (/data)"         stock  ': > $R/data/cinder/once_stock'
scenario "one-shot boot-to-stock (/contents)"     stock  ': > $R/contents/cinderhome_once'
scenario "one-shot fires even when latched clear" stock  ': > $R/data/cinder/once_stock; echo 1 > $R/data/cinder/bootcount'

# the log-redirect trap that caused the brick: unwritable log dir must NOT stop the exec
scenario "log path unwritable -> still execs"     cinder 'chmod 555 $R/contents'

# The one-shot must be self-undoing: consumed on the boot it fires, so the NEXT boot is Cinder
# again. Without that it would be a one-way trip for anyone without a cable to undo it.
scenario "one-shot is consumed (arms once)"       stock  ': > $R/data/cinder/once_stock; echo 0 > $R/data/cinder/bootcount'
if [ ! -f "$LAST_R/data/cinder/once_stock" ]; then
    printf '  ok    %-46s -> %s\n' "one-shot flag consumed" "gone"; PASS=$((PASS+1))
else
    printf '  FAIL  %-46s -> %s\n' "one-shot flag consumed" "still present"; FAIL=$((FAIL+1))
fi
n=$(cat "$LAST_R/data/cinder/bootcount" 2>/dev/null)
if [ "$n" = "0" ]; then
    printf '  ok    %-46s -> %s\n' "one-shot costs no bad-boot life" "$n"; PASS=$((PASS+1))
else
    printf '  FAIL  %-46s -> %s (want 0)\n' "one-shot costs no bad-boot life" "$n"; FAIL=$((FAIL+1))
fi

echo
echo "post-checks:"
R="$LAST_R"
scenario "counter persists across a failed boot"  cinder 'echo 1 > $R/data/cinder/bootcount'
n=$(cat "$LAST_R/data/cinder/bootcount" 2>/dev/null)
if [ "$n" = "2" ]; then printf '  ok    %-46s -> %s\n' "counter incremented 1 -> 2" "$n"; PASS=$((PASS+1))
else printf '  FAIL  %-46s -> %s (want 2)\n' "counter incremented 1 -> 2" "$n"; FAIL=$((FAIL+1)); fi

echo
echo "crash supervisor:"
# Sandbox constants (see build_launcher): MAX_FAST=3, MAX_TOTAL=4, HEALTHY_S=2. A "healthy" stub
# therefore runs 3 s; a "fast crash" exits immediately.

scenario "SEGV once -> respawns and survives"     cinder 'stub_crash_then_ok $R 139 1'
check "  ran cinder-home twice" "$(runs_of "$LAST_R")" 2

# The respawned run is told so: appmgr foregrounds only the first, and the app has to know.
stub_envmark()      { { stub_head "$1"; printf 'echo "${CINDER_RESPAWN:-no}" >> "%s/env"\n[ "$n" -le 1 ] && exit 139\nsleep 3\nexit 0\n' "$1"; } > "$1/cinder"; chmod +x "$1/cinder"; }
scenario "a respawn is marked as one"               cinder 'stub_envmark $R'
check "  first run unmarked, respawn marked" "$(tr '\n' ' ' < "$LAST_R/env")" "no 1 "
scenario "rc 43 (dead Sony IPC) -> restarted"      cinder 'stub_crash_then_ok $R 43 1'
check "  ran cinder-home twice" "$(runs_of "$LAST_R")" 2
scenario "rc 43 a second time -> handed back"       cinder 'stub_always $R 43 0'
check "  restarted once, not in a loop" "$(runs_of "$LAST_R")" 2

scenario "3 fast crashes -> hands boot to stock"  stock  'stub_always $R 139 0'
check "  gave up after MAX_FAST" "$(runs_of "$LAST_R")" 3

# Slow crashes must NOT trip the consecutive counter — each healthy run resets it — but the
# absolute per-boot cap still ends the loop, so a 3-s crash cycle cannot spin forever.
scenario "slow crashes reset the tally, cap ends it" stock 'stub_always $R 134 3'
check "  gave up after MAX_TOTAL" "$(runs_of "$LAST_R")" 4

# The three deaths that mean "do not bring me back". Each must run exactly once and leave the
# reboot decision to appmgr, exactly as before the supervisor existed.
scenario "rc 42 (watchdog) is NOT respawned"      cinder 'stub_always $R 42 0'
check "  ran once" "$(runs_of "$LAST_R")" 1
scenario "rc 0 (boot-to-stock) is NOT respawned"  cinder 'stub_always $R 0 0'
check "  ran once" "$(runs_of "$LAST_R")" 1
scenario "SIGTERM (143) is NOT respawned"         cinder 'stub_always $R 143 0'
check "  ran once" "$(runs_of "$LAST_R")" 1

# An rc nobody recognised falls through to the old behaviour rather than respawning — a bug in
# the accounting degrades to the pre-supervisor net instead of disabling it.
scenario "unknown rc 7 is NOT respawned"          cinder 'stub_always $R 7 0'
check "  ran once" "$(runs_of "$LAST_R")" 1

# The escape for the escape: both kill switches restore the plain exec.
scenario "kill switch (/data) -> single exec"     cinder 'stub_always $R 139 0; : > $R/data/cinder/no_respawn'
check "  ran once" "$(runs_of "$LAST_R")" 1
scenario "kill switch (USB-MSC) -> single exec"   cinder 'stub_always $R 139 0; : > $R/contents/cinderhome_norespawn'
check "  ran once" "$(runs_of "$LAST_R")" 1

# A hot-swap that lands between two launches must not burn the whole budget on rc=127.
scenario "binary vanishes mid-session -> stock"   stock  'stub_vanish $R'
check "  ran once" "$(runs_of "$LAST_R")" 1

# rc 126/127 = the binary could not even start (half-copied update, missing library). appmgr must
# not be handed a dead app (black screen, issue #62): the launcher goes to stock, once, no respawn.
scenario "rc 126 (cannot execute) -> stock"       stock  'stub_always $R 126 0'
check "  ran once" "$(runs_of "$LAST_R")" 1
scenario "rc 127 (not found) -> stock"            stock  'stub_always $R 127 0'
check "  ran once" "$(runs_of "$LAST_R")" 1

# ── STATIC: flags this device's toolbox does not accept ───────────────────────────────────────
# The launcher runs at normal boot with the DEVICE's tools, and /bin/mv is toolbox. Toolbox mv
# rejects `-f` outright — "failed on '-f'", rc 255, and it moves NOTHING (measured on device
# 2026-08-19). The log rotation carried `mv -f` for weeks and therefore never ran once, so every
# boot destroyed the previous boot's log: the exact evidence the rotation exists to keep. This
# sandbox cannot catch that, because the host's GNU mv accepts the flag — so it is asserted on the
# text instead. (`rm -f` is fine: toolbox rm complains about the flag and still removes the files.)
# ── the wired volume curve (2026-09-13) ─────────────────────────────────────────────────────────
# `wm1a` and `w1` need tables a stock NW-A50 does not have. The reference device failed to apply
# its curve on every boot and the only record was a bare FAILED in logcat. The launcher now looks
# for the table first and says which one is missing in cinderhome.log. Since 2026-09-29 `stock`
# applies the plain A50 table (no regional limit) and `region` runs nothing at all.
# The helper stub records the argument it was run with, so "not run" is observable.
VT_STUB='mkdir -p $R/audio_dac; printf "#!/bin/sh\necho \$1 > $R/voltable_ran\n" > $R/voltable; chmod +x $R/voltable'
vt_ran() { cat "$1/voltable_ran" 2>/dev/null || echo not-run; }
scenario "volume curve wm1a, table missing"        cinder "$VT_STUB"'; echo wm1a > $R/contents/cinder_voltable.conf'
check "  the log names the missing table" "$(grep -c "needs Sony's ov_127x.tbl" "$LAST_R/contents/cinderhome.log")" 1
check "  the helper is not run" "$(vt_ran "$LAST_R")" not-run
scenario "volume curve wm1a, table present"        cinder "$VT_STUB"'; : > $R/audio_dac/ov_127x.tbl; echo wm1a > $R/contents/cinder_voltable.conf'
check "  the helper runs with wm1a" "$(vt_ran "$LAST_R")" wm1a
check "  the log says applied" "$(grep -c 'volume curve: wm1a applied' "$LAST_R/contents/cinderhome.log")" 1
# A stock NW-A50 never has the table in Sony's directory: the installer copies the user's own copy
# into Cinder's (install_cinderhome.sh 1f3b). The launcher must count that as present.
scenario "volume curve wm1a, table in Cinder's dir" cinder "$VT_STUB"'; mkdir -p $R/cinder_dac; : > $R/cinder_dac/ov_127x.tbl; echo wm1a > $R/contents/cinder_voltable.conf'
check "  the helper runs with wm1a" "$(vt_ran "$LAST_R")" wm1a
check "  nothing is reported missing" "$(grep -c 'needs Sony' "$LAST_R/contents/cinderhome.log")" 0
scenario "volume curve stock lifts the region limit" cinder "$VT_STUB"'; echo stock > $R/contents/cinder_voltable.conf'
check "  the helper runs with stock" "$(vt_ran "$LAST_R")" stock
check "  the log says applied" "$(grep -c 'volume curve: stock applied' "$LAST_R/contents/cinderhome.log")" 1
scenario "volume curve region applies nothing"     cinder "$VT_STUB"'; echo region > $R/contents/cinder_voltable.conf'
check "  the helper is not run" "$(vt_ran "$LAST_R")" not-run
check "  the log says the boot table stays" "$(grep -c 'keeping the table the boot script loaded' "$LAST_R/contents/cinderhome.log")" 1
# /contents can be unreadable early in a boot. No conf must never mean "lift the limit".
scenario "volume curve, no conf applies nothing"   cinder "$VT_STUB"'; rm -f $R/contents/cinder_voltable.conf'
check "  the helper is not run" "$(vt_ran "$LAST_R")" not-run

R="$(mktemp -d "$SP/static.XXXXXX")"; build_launcher "$R"
# Code lines only — the comment above the rotation names the broken form on purpose.
if grep -n '^[^#]*mv -f' "$R/launch.sh" >/dev/null 2>&1; then
    printf '  FAIL  %-46s -> %s\n' "launcher uses no 'mv -f' (toolbox rejects it)" "$(grep -c '^[^#]*mv -f' "$R/launch.sh") use(s)"
    FAIL=$((FAIL+1))
else
    printf '  ok    %-46s -> none\n' "launcher uses no 'mv -f' (toolbox rejects it)"
    PASS=$((PASS+1))
fi

# THE EQ HAND-BACK (2026-10-04). Cinder leaves its ten-band selected in Sony's sound service; the
# launcher runs `cinder-home --stock-eq` once on the way to stock. It sits on the escape path, so
# what matters most is what it must NOT do: run twice, run when Cinder never ran, or hold stock up.
echo "EQ hand-back on the way to stock:"
eq_runs() { sleep 0.3; [ -f "$1/eqruns" ] && wc -l < "$1/eqruns" || echo 0; }
mark() { [ -f "$1/data/cinder/eq_owned" ] && echo set || echo clear; }
scenario "a normal start marks the EQ as Cinder's"  cinder ':'
check "  the marker is written"      "$(mark "$LAST_R")" set
check "  the helper is not run"      "$(eq_runs "$LAST_R")" 0
scenario "cable escape after Cinder ran"            stock  "$CABLE"'; : > $R/data/cinder/eq_owned'
check "  the helper runs once"       "$(eq_runs "$LAST_R")" 1
check "  the marker is spent"        "$(mark "$LAST_R")" clear
check "  a second escape runs nothing" "$(sh "$LAST_R/launch.sh" 2>/dev/null | grep -c STOCK; eq_runs "$LAST_R")" "1
1"
scenario "cable escape, Cinder never ran"           stock  "$CABLE"
check "  the helper is not run"      "$(eq_runs "$LAST_R")" 0
scenario "bad-boot latch hands the EQ back"         stock  'echo 9 > $R/data/cinder/bootcount; : > $R/data/cinder/eq_owned'
check "  the helper runs once"       "$(eq_runs "$LAST_R")" 1
scenario "crash hand-over hands the EQ back"        stock  'stub_always $R 139 0'
check "  the helper runs once"       "$(eq_runs "$LAST_R")" 1
check "  and is not counted as a run of the app" "$(runs_of "$LAST_R")" 3
scenario "a marker that cannot be spent runs nothing" stock "$CABLE"'; mkdir -p $R/data/cinder/eq_owned/x'
check "  the helper is not run"      "$(eq_runs "$LAST_R")" 0
scenario "a missing app runs nothing"               stock  "$CABLE"'; : > $R/data/cinder/eq_owned; rm -f $R/cinder'
check "  stock still starts, marker spent" "$(mark "$LAST_R")" clear
T0=$(date +%s)
scenario "a helper that hangs does not hold stock"  stock  "$CABLE"'; : > $R/data/cinder/eq_owned; : > $R/eqhang'
check "  stock started in under 5 s" "$([ $(( $(date +%s) - T0 )) -lt 5 ] && echo yes || echo no)" yes

# The installer leaves the counter at 0 rather than absent: absent is the guard's "launcher never
# ran" reading (cinder-guard.sh), and an install is not that.
check "installer writes bootcount 0, never removes it" \
  "$(grep -c '^echo 0 > /data/cinder/bootcount$' "$SRC"; awk "/<<'LAUNCH_EOF'/{f=1} /^LAUNCH_EOF\$/{f=0} !f" "$SRC" | grep -c 'rm -f.*/data/cinder/bootcount')" "1
0"
# The installer's own check on the file it has just written, on the whole launcher and on one cut off
# every 97 bytes after the line the old check looked for (90 lines above the end).
GATE="$(sed -n '/^LAUNCH_EOF$/,/^fi$/p' "$SRC" | sed -n 's/^if ! \(.*\); then$/\1/p' | head -1)"
awk "/<<'LAUNCH_EOF'/{f=1;next} /^LAUNCH_EOF\$/{f=0} f" "$SRC" > "$SP/whole"
gate() { BB=env LAUNCH="$1" bash -c "$GATE"; }
cp "$SP/whole" "$SP/cut.tmp"
check "installer takes the whole launcher" "$(gate "$SP/cut" && echo yes || echo no)" yes
size=$(wc -c < "$SP/whole"); from=$(grep -bF 'exec "$HOME_BIN"' "$SP/whole" | tail -1 | cut -d: -f1); taken=0; cuts=0
for ((n = from; n < size - 1; n += 97)); do
  head -c "$n" "$SP/whole" > "$SP/cut.tmp"; cuts=$((cuts+1)); gate "$SP/cut" && taken=$((taken+1))
done
head -c $((size - 2)) "$SP/whole" > "$SP/cut.tmp"; gate "$SP/cut" && taken=$((taken+1))
check "installer refuses it cut off anywhere after that ($cuts lengths)" "$taken" 0
rm -rf "$SP"/lt.*
echo
echo "$PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
