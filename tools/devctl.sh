#!/usr/bin/env bash
# devctl.sh — drive a dev-channel player over adb without looking at it. Nothing is installed:
# buttons and touches are injected with sendevent, so Cinder reads them as if pressed.
#
#   tools/devctl.sh key play|next|prev|volup|voldn|power   one press
#   tools/devctl.sh hold voldn|volup|play|next|prev MS     hold a key MS milliseconds (ramp tests)
#   tools/devctl.sh tap X Y                                screen coordinates, 480x800
#   tools/devctl.sh swipe X0 Y0 X1 Y1                      one drag
#   tools/devctl.sh swipeback X0 Y0 X1 Y1                  a drag taken back: there, a pause, back, let go
#   tools/devctl.sh holddrag X0 Y0 X1 Y1 [MS]              hold MS (700), then drag
#   tools/devctl.sh shot [out.png]                         cinder-home/tools/screenshot.sh (~17 s: misses toasts)
#   tools/devctl.sh fbshot [out.png]                       the visible framebuffer page as it is, ~1 s:
#                                                          catches a 1.8 s toast; needs python3 + Pillow. A dark
#                                                          screen keeps its last frame: `wake` first
#   tools/devctl.sh state                                  playing?, codec, screen, suspend
#   tools/devctl.sh log [N]                                last N lines of cinderhome.log
#   tools/devctl.sh wait PATTERN [SECONDS] [AFTER]        block until cinderhome.log has a line matching
#                                                          PATTERN (grep -E) after line AFTER (default: now);
#                                                          exit 1 on timeout (default 60 s). adb shell's own
#                                                          exit code is always 0, so `until adb shell grep` never waits
#   tools/devctl.sh latency [KEY]                          press KEY (default play) and time it ON the player:
#                                                          press -> first PCM stream RUNNING, /proc/uptime (10 ms)
#   tools/devctl.sh wake                                   light the screen if it is dark (Power only then — a
#                                                          blind Power press toggles it OFF on a lit screen)
#   tools/devctl.sh stalls [N]                             dev build: the last N render-loop stalls
#                                                          (> 50 ms, screen on) and slow housekeeping
#   tools/devctl.sh sh 'CMD'                               run CMD, exit with ITS code (adb shell's is always 0)
#   tools/devctl.sh probe ARGS...                          push and run cinder-probe (dev build)
#   tools/devctl.sh hci on|off|pull DIR                    Sony's HCI trace (btsnoop) in /tmp
#   tools/devctl.sh set [PATTERN | KEY=VALUE… | restore | adv …]   settings, live (tools/devset.sh)
#   tools/devctl.sh cmd 'CMD' ['CMD'…]                     playback with no screen (dev build): state,
#                                                          play, pause, next, prev, seek MS, repeat 0-3, shuffle 0|1,
#                                                          find TEXT, album ID|TEXT [SONG] (replaces the queue),
#                                                          restore (reload /tmp/cinder_restore_*.conf),
#                                                          rescan (as Settings > Database)
#   tools/devctl.sh rescan                                 `cmd rescan`, then wait for its end (up to 40 min);
#                                                          exit 1 if it was declined or never settled. Do not
#                                                          reboot or install until it ends
#   tools/devctl.sh queue save|restore DIR                 back up the queue; put it back with no reboot
#
# /tmp is a 32 MB RAM disk and the HCI trace grows ~130 KB/s on LDAC (~40 KB/s on AAC): it fills
# /tmp in about four minutes, and a full /tmp breaks Cinder's own status files. Pull and delete
# often; `hci off` only closes it if cinder-probe fits in /tmp, so turn it off BEFORE it fills.
# Touch is protocol A: without SYN_MT_REPORT the app ignores the contact. The panel's raw range
# is 2x the screen. Never inject code 35 (the Hold switch).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
TOUCH=/dev/input/event1 KEYS=/dev/input/event4 PWR=/dev/input/event0
BB=/system/xbin/busybox
LIBS=/system/vendor/sony/lib:/system/vendor/cinder/lib:/system/lib
sh_() { adb shell "$1" </dev/null; }

case "${1:-}" in
key)
    case "${2:-}" in
        play) c=28 ;; next) c=106 ;; prev) c=105 ;; volup) c=115 ;; voldn) c=114 ;; power) c=116 ;;
        *) echo "key: play|next|prev|volup|voldn|power" >&2; exit 2 ;;
    esac
    n=$KEYS; [ "$c" = 116 ] && n=$PWR
    sh_ "sendevent $n 1 $c 1; sendevent $n 0 0 0; sendevent $n 1 $c 0; sendevent $n 0 0 0" ;;
hold)   # hold a key for MS milliseconds (volume ramp tests): devctl.sh hold voldn 2000
    case "${2:-}" in
        play) c=28 ;; next) c=106 ;; prev) c=105 ;; volup) c=115 ;; voldn) c=114 ;;
        *) echo "hold: play|next|prev|volup|voldn MS" >&2; exit 2 ;;
    esac
    ms="${3:?hold KEY MS}"
    sh_ "sendevent $KEYS 1 $c 1; sendevent $KEYS 0 0 0; usleep $((ms * 1000)) 2>/dev/null || sleep $(awk "BEGIN{print $ms/1000}"); sendevent $KEYS 1 $c 0; sendevent $KEYS 0 0 0" ;;
tap)
    x=$(( $2 * 2 )) y=$(( $3 * 2 ))
    sh_ "sendevent $TOUCH 1 330 1; sendevent $TOUCH 3 48 40; sendevent $TOUCH 3 50 40; sendevent $TOUCH 3 53 $x; sendevent $TOUCH 3 54 $y; sendevent $TOUCH 0 2 0; sendevent $TOUCH 0 0 0; sendevent $TOUCH 3 48 0; sendevent $TOUCH 0 2 0; sendevent $TOUCH 1 330 0; sendevent $TOUCH 0 0 0" ;;
swipe|holddrag|swipeback)
    x0=$(($2*2)) y0=$(($3*2)) x1=$(($4*2)) y1=$(($5*2)) n=12
    # One write a step: a `sendevent` per value was six processes a step, and on a busy player the
    # first step took so long that Cinder read the swipe as a hold (12-21). An event is 8 bytes of
    # time (the kernel's), then type, code and value, little-endian.
    ev() { printf '$Z\\%03o\\000\\%03o\\%03o\\%03o\\%03o\\000\\000' "$1" $(($2 & 255)) $(($2 >> 8)) $(($3 & 255)) $(($3 >> 8)); }
    at() { ev 3 53 "$1"; ev 3 54 "$2"; }
    cmd="Z='\\000\\000\\000\\000\\000\\000\\000\\000'; H=\"$(ev 3 48 40)$(ev 3 50 40)\"; S=\"$(ev 0 2 0)$(ev 0 0 0)\"; w() { printf \"\$1\" > $TOUCH; };"
    cmd+=" w \"$(ev 1 330 1)\$H$(at "$x0" "$y0")\$S\";"
    [ "$1" = holddrag ] && cmd+=" usleep $((${6:-700}*1000));"
    for ((i=1;i<=n;i++)); do
        cmd+=" w \"\$H$(at $(( x0+(x1-x0)*i/n )) $(( y0+(y1-y0)*i/n )))\$S\";"
    done
    if [ "$1" = swipeback ]; then
        cmd+=" usleep 400000;"
        for ((i=n-1;i>=0;i--)); do
            cmd+=" w \"\$H$(at $(( x0+(x1-x0)*i/n )) $(( y0+(y1-y0)*i/n )))\$S\";"
        done
    fi
    sh_ "$cmd w \"$(ev 3 48 0)$(ev 0 2 0)$(ev 1 330 0)$(ev 0 0 0)\"" ;;
shot) shift; exec bash cinder-home/tools/screenshot.sh "$@" ;;
fbshot)
    # fb0 page 0 is the page on screen (BGRA, 480x800); one dd, one pull, no app involved.
    out="${2:-fbshot.png}" raw=$(mktemp)
    sh_ "dd if=/dev/graphics/fb0 of=/data/local/tmp/fb.raw bs=1536000 count=1 2>/dev/null" &&
        adb pull /data/local/tmp/fb.raw "$raw" >/dev/null 2>&1
    sh_ "rm /data/local/tmp/fb.raw"
    python3 - "$raw" "$out" <<'PY' || { rm -f "$raw"; exit 1; }
import sys
from PIL import Image
d = open(sys.argv[1], 'rb').read()
Image.frombytes('RGBA', (480, 800), d, 'raw', 'BGRA').convert('RGB').save(sys.argv[2])
PY
    rm -f "$raw"; echo "$out" ;;
set) shift; exec bash tools/devset.sh "$@" ;;
cmd) shift
     [ $# -gt 0 ] || { echo "cmd: state | play | pause | toggle | next | prev | next_album | prev_album | seek MS | repeat 0-3 | shuffle 0|1 | find TEXT | album ID|TEXT [SONG] | restore | reload | rescan | radio N (-1 stops) | fm 0|1 | wifi 0|1 (one quoted command per argument: cmd 'wifi 1')" >&2; exit 2; }
     # One command a line; the shell answers in cinder_cmd.out within its 1 s tick.
     body=$(printf '%s\n' "$@")
     # adb's shell writes 0600 root: cinder-home (uid 100) must be able to read it.
     sh_ "rm /tmp/cinder_cmd.out 2>/dev/null; printf '%s\n' '$body' > /tmp/cinder_cmd; chmod 644 /tmp/cinder_cmd"
     # 10 s: behind a dark screen the shell's tick slows and an answer can take over 5 s.
     for _ in $(seq 20); do
         sleep 0.5
         out=$(sh_ 'cat /tmp/cinder_cmd.out 2>/dev/null' | tr -d '\r')
         [ -n "$out" ] && { printf '%s\n' "$out"; exit 0; }
     done
     echo "no answer in 10 s (a stable build, or cinder-home not running?)" >&2; exit 1 ;;
rescan)
    from=$(adb shell 'wc -l < /contents/cinderhome.log' | tr -d '\r ')
    tools/devctl.sh cmd rescan || exit 1
    end=$(tools/devctl.sh wait 'rescan: .*(campaign|declined|unavailable|not up yet|rc=20)' 2400 "$from") || exit 1
    echo "$end"; case "$end" in *finished*) exit 0 ;; *) exit 1 ;; esac ;;
queue)
    # Back up the owner's queue before a test that replaces it; put it back with no reboot.
    d=${3:?"queue save|restore DIR"}
    case "${2:-}" in
        save) mkdir -p "$d" && adb pull /data/cinder/queue.conf "$d/" && adb pull /data/cinder/resume.conf "$d/" ;;
        restore)
            # cinder-home copies these over the live files itself (its own save would race an adb copy).
            adb push "$d/queue.conf" /tmp/cinder_restore_queue.conf && adb push "$d/resume.conf" /tmp/cinder_restore_resume.conf || exit 1
            sh_ "chmod 644 /tmp/cinder_restore_queue.conf /tmp/cinder_restore_resume.conf"
            exec "$0" cmd restore ;;
        *) echo "queue save|restore DIR" >&2; exit 2 ;;
    esac ;;
state)
    # mtkbt only uses CPU while A2DP is streaming, so its tick count moving = playing over BT.
    sh_ 'p=$(ps | grep "[/]bin/mtkbt" | '"$BB"' awk "{print \$2}"); a=$(cut -d" " -f14 /proc/$p/stat); sleep 2; b=$(cut -d" " -f14 /proc/$p/stat)
         echo "uptime $(cut -d" " -f1 /proc/uptime)   bt streaming: $([ "$b" != "$a" ] && echo yes || echo no)"
         grep -E "bt-sound:|screen: |suspend: (idle|Power|screen)|bt-codec:" /contents/cinderhome.log | tail -4
         echo "aac: $(cat /tmp/cinder_aac_status 2>/dev/null)"; tail -2 /tmp/cinder_aac.log' ;;
log) sh_ "tail -${2:-30} /contents/cinderhome.log" ;;
wait)
    pat="$2"; secs="${3:-60}"
    from="${4:-$(adb shell 'wc -l < /contents/cinderhome.log' | tr -d '\r ')}"
    end=$(( $(date +%s) + secs ))
    while [ "$(date +%s)" -lt "$end" ]; do
        hit="$(adb shell "tail -n +$((from + 1)) /contents/cinderhome.log" 2>/dev/null | tr -d '\r' | grep -aE -m1 -- "$pat")" || true
        [ -n "$hit" ] && { echo "$hit"; exit 0; }
        sleep 1
    done
    echo "wait: no line matching '$pat' within ${secs} s" >&2; exit 1 ;;
latency)
    case "${2:-play}" in play) c=28 ;; next) c=106 ;; prev) c=105 ;; *) echo "latency: play|next|prev" >&2; exit 2 ;; esac
    sh_ "t0=\$(cut -d' ' -f1 /proc/uptime); sendevent $KEYS 1 $c 1; sendevent $KEYS 0 0 0; sendevent $KEYS 1 $c 0; sendevent $KEYS 0 0 0
         i=0; while [ \$i -lt 1000 ]; do grep -l RUNNING /proc/asound/card0/pcm*p/sub0/status >/dev/null 2>&1 && break; i=\$((i+1)); done
         t1=\$(cut -d' ' -f1 /proc/uptime); echo \"press at \$t0, stream RUNNING at \$t1 (\$(grep -l RUNNING /proc/asound/card0/pcm*p/sub0/status 2>/dev/null | head -1))\"" ;;
wake)
    # The idle timeout says only "panel off"; a touch lights it again and is not passed on.
    # Brightness(0) is logged after SLEEP and after "panel off", so it says nothing of its own.
    last="$(adb shell 'grep -aE "input: touch (WAKE|SLEEP)|SetLCDBacklightBrightness|screen: " /contents/cinderhome.log | grep -v "Brightness(0)" | tail -1' | tr -d '\r')"
    case "$last" in *locked*) ;; *"panel off"*) "$0" tap 240 1; sleep 0.5; echo "screen: woken (touch)"; exit 0 ;; *SLEEP*) ;; *) echo "screen: already on"; exit 0 ;; esac
    from="$(adb shell 'wc -l < /contents/cinderhome.log' | tr -d '\r ')"
    "$0" key power >/dev/null
    "$0" wait 'touch WAKE' 10 "$from" >/dev/null && echo "screen: woken" ;;
stalls) sh_ "grep -a \"stall: \" /contents/cinderhome.log | tail -${2:-30}" ;;
sh)
    # Sony's adbd predates adb's shell protocol, so `adb shell` exits 0 whatever the command did.
    # Ask the player for the code on a last line of its own, then strip it. The command runs in a
    # subshell so its own `exit N` still reaches the marker.
    shift
    out=$(sh_ "( $* ); printf '\n__rc=%d' \$?" | tr -d '\r')
    case "$out" in
        *__rc=*) rc=${out##*__rc=}; out=${out%__rc=*}; out=${out%$'\n'} ;;
        *) echo "sh: no exit code from the player (is adb connected?)" >&2; rc=255 ;;
    esac
    printf '%s' "$out"
    exit "$rc" ;;
probe)
    shift
    adb push cinder-home/dist/dev/cinder-probe /tmp/cinder-probe >/dev/null || exit 1
    sh_ "chmod 755 /tmp/cinder-probe; cd /tmp; LD_LIBRARY_PATH=$LIBS $BB timeout -t 60 /tmp/cinder-probe $* 2>&1" ;;
hci)
    case "${2:-}" in
        on|off) "$0" probe --btlink hci "$2" | grep -E "SetHci|sniffer" ;;
        pull) mkdir -p "${3:?hci pull DIR}"
              for f in $(sh_ 'ls /tmp/hci_sniffer_log_*.cfa 2>/dev/null' | tr -d '\r'); do adb pull "$f" "$3/" >/dev/null && echo "$3/$(basename "$f")"; done ;;
        *) echo "hci: on|off|pull DIR" >&2; exit 2 ;;
    esac ;;
*) sed -n 2,15p "$0"; exit 2 ;;
esac
