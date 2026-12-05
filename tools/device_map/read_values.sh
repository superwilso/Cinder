#!/system/bin/sh
# read_values.sh — ON-DEVICE reader of the sysfs/procfs values Cinder's code names. Run by
# tools/map_player.sh and by the installer's live map; the paths come in /tmp/cinder_map.paths.
# Prints "path<TAB>base64" per readable file, "SKIP<TAB>path<TAB>why" per refusal. READ-ONLY.
BB=/xbin/busybox; [ -x $BB ] || BB=/system/xbin/busybox
bad() {
    case "$1" in
        /proc/regmon*) echo "a read needs a write to target first";;
        /proc/icx_audio*) echo "a partial read wedges the codec";;
        /sys/power/wait_for_fb*) echo "blocks; the app's suspend handshake";;
        */duty|/dev/*|/sys/kernel/debug*) echo "not data, or harmful";;
        /proc/self*|/proc/\**|/proc/[0-9]*) echo "per-process";;
        *) return 1;;
    esac
}
one() {
    [ -f "$1" ] || return 0
    if why=$(bad "$1"); then printf "SKIP\t%s\t%s\n" "$1" "$why"; return 0; fi
    v=$($BB timeout -t 2 $BB head -c 65536 "$1" 2>/dev/null | $BB base64 | $BB tr -d "\n") || true
    printf "%s\t%s\n" "$1" "$v"
}
while read -r p; do
    case "$p" in
        */) for f in $p*; do one "$f"; done;;
        *) for f in $p; do
               if [ -d "$f" ]; then for g in "$f"/*; do one "$g"; done; else one "$f"; fi
           done;;
    esac
done < /tmp/cinder_map.paths
