#!/usr/bin/env bash
# check_arm_payload.sh — what a runner CAN say about the committed ARM payload without building it.
#
#   tools/check_arm_payload.sh [DIR]      (default: cinder-home/dist/stable)
#
# WHY THIS IS NOT A LINKING BUILD. cinder-home and cinder-probe link against a dozen of Sony's own
# libraries — libeaselcore, libpstcore, the PlayerService, Bluetooth and MediaStore clients — taken
# from the player's firmware. Those are Sony's files and cannot be put on a public runner. So the
# link gate is tools/release.sh, which rebuilds the payload from source before every tag and refuses
# to tag unless the committed bytes match (docs/SHORTCOMINGS.md A1 and D4).
#
# What CAN be checked from the binaries alone is whether they fit the player they are going to, and
# every check here is a way a payload can pass every other gate and still fail on the device:
#   * the ARCHITECTURE — a host build committed by accident installs cleanly and cannot run;
#   * the GLIBC FLOOR — the player has glibc 2.23. A symbol versioned GLIBC_2.24 or later fails at
#     exec, on the device, with a loader error nobody sees;
#   * the LIBRARIES — a new NEEDED entry the firmware does not have fails the same way. The list
#     below is every library the two binaries use today; adding one should be a decision, so it is
#     an edit here rather than something that slips through;
#   * STATIC HELPERS — build.sh builds every setuid helper static (musl). A dynamic one means the
#     build changed underneath them, and a setuid binary that loads libraries is not what was
#     reviewed.
#
# A script, not inline YAML, for the rule this repository keeps relearning: a check CI runs and a
# contributor cannot is a check that fails for the first time on a runner.
set -uo pipefail
cd "$(dirname "$0")/.." || { echo "cannot reach the repo root" >&2; exit 2; }

DIR="${1:-cinder-home/dist/stable}"
[ -d "$DIR" ] || { echo "no payload directory: $DIR" >&2; exit 2; }
command -v readelf >/dev/null || { echo "readelf (binutils) is needed" >&2; exit 2; }
command -v file >/dev/null || { echo "file is needed" >&2; exit 2; }

DYNAMIC=(cinder-home)
# cinder-probe is dev-channel only (dist/stable carries it until the release after 0.3.14).
[ -f "$DIR/cinder-probe" ] && DYNAMIC+=(cinder-probe)
HELPERS=(cinder-umount cinder-power cinder-msc cinder-clock cinder-fm cinder-voltable cinder-battery)
# cinder-hagowrap (the `preload` component) stands in front of every Sony service: static, like the
# helpers. In dist/stable from the release after 0.3.14; checked when present.
[ -f "$DIR/cinder-hagowrap" ] && HELPERS+=(cinder-hagowrap)
# The `wifi` component's helper and programs (static, like every helper) when this build has them.
for b in cinder-wifi wifi-wpa_supplicant wifi-wpa_cli wifi-iw wifi-curl wifi-shairport-sync wifi-openssl wifi-shairport-sync-ap2 wifi-nqptp; do [ -f "$DIR/$b" ] && HELPERS+=("$b"); done

# Every shared library the dynamic binaries may need: Sony's service clients from vendor/sony/lib,
# the firmware's libc++ 3.9 runtime, ALSA, and glibc 2.23 itself. libMali_linux.so (the deleted GPU
# path) stays allowed until the release after 0.3.14 replaces the committed binaries that need it.
ALLOWED_LIBS="
libeaselcore.so libeaselcui.so libpstcore.so libappmgrservice.so
libPlayerServiceClient.so libPlayerServiceClientUtil.so libEffectCtrlDmp.so libPowerMgrServiceClient.so
libUsbDeviceAudioPlayerService.so libBtCommonService.so libBtTransmitterService.so libVolumeService.so
libMediaStoreServiceClient.so libNfcService.so libTunerPlayerService.so libAudioInPlayerService.so
libBtPlayerService.so libDisplayService.so libUsbMgrServiceFw.so libConnMgrService.so
libUsbDeviceConnectionService.so libFuncMgrService.so libSoundServiceSettingsDmp.so
libc++.so.1 libcxxrt.so.1 libgcc_s.so.1 libMali_linux.so libasound.so
libpthread.so.0 libdl.so.2 libm.so.6 libc.so.6 ld-linux-armhf.so.3
"
LOADER=/lib/ld-linux-armhf.so.3

FAIL=0
bad()  { printf '  FAIL  %-16s %s\n' "$1" "$2"; FAIL=1; }
good() { printf '  ok    %-16s %s\n' "$1" "$2"; }

is_arm() { case "$(file -b "$1")" in *"ELF 32-bit LSB"*ARM*EABI5*) return 0 ;; *) return 1 ;; esac; }

for b in "${DYNAMIC[@]}"; do
    f="$DIR/$b"
    [ -f "$f" ] || { bad "$b" "missing"; continue; }
    is_arm "$f" || { bad "$b" "not a 32-bit ARM EABI5 ELF: $(file -b "$f")"; continue; }

    interp="$(readelf -l "$f" 2>/dev/null | sed -n 's/.*Requesting program interpreter: \(.*\)\]/\1/p')"
    [ "$interp" = "$LOADER" ] || bad "$b" "interpreter is '${interp:-none}', the player's is $LOADER"

    newest="$(readelf -V "$f" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?' | sort -uV | tail -1)"
    too_new="$(readelf -V "$f" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sort -uV \
               | awk -F'[_.]' '$2 > 2 || ($2 == 2 && $3 > 23)')"
    [ -z "$too_new" ] || bad "$b" "needs glibc newer than the player's 2.23: $(echo $too_new)"

    cxx="$(readelf -V "$f" 2>/dev/null | grep -oE '(GLIBCXX|CXXABI)_[0-9.]+' | sort -u | head -3)"
    [ -z "$cxx" ] || bad "$b" "needs libstdc++ ($(echo $cxx)); the player's C++ runtime is libc++ 3.9"

    unknown=""
    for lib in $(readelf -d "$f" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
        case " $(echo $ALLOWED_LIBS) " in *" $lib "*) ;; *) unknown="$unknown $lib" ;; esac
    done
    [ -z "$unknown" ] || bad "$b" "needs libraries the player is not known to have:$unknown"

    [ -z "$too_new$cxx$unknown" ] && [ "$interp" = "$LOADER" ] \
        && good "$b" "ARM, $LOADER, newest ${newest:-no glibc symbols}, $(readelf -d "$f" | grep -c NEEDED) libraries all known"
done

for b in "${HELPERS[@]}"; do
    f="$DIR/$b"
    [ -f "$f" ] || { bad "$b" "missing"; continue; }
    is_arm "$f" || { bad "$b" "not a 32-bit ARM EABI5 ELF: $(file -b "$f")"; continue; }
    if readelf -l "$f" 2>/dev/null | grep -q 'program interpreter' \
       || readelf -d "$f" 2>/dev/null | grep -q '(NEEDED)'; then
        bad "$b" "is dynamically linked; every setuid helper is built static"
    else
        good "$b" "ARM, static"
    fi
done

# libcinder_mono.so is loaded INTO Sony's SoundServiceFw, where a loader error or a crash switches the
# player off. So its rules are tighter than the app's: a shared object, glibc 2.23, and nothing but
# glibc itself — the service must not have to find a library it did not already load. The bt-aac
# pair (libcinder_aac.so and the encoder it loads) go into the Bluetooth service on the same terms;
# they are checked when present, since a dist/ from before 0.3.19 has none.
for b in libcinder_mono.so libcinder_aac.so libfdk-aac-enc.so wifi-libfdk-aac-dec.so libcinder_atrac.so libcinder_fmrec.so libcinder_btwatch.so; do
f="$DIR/$b"
if [ ! -f "$f" ]; then
    if [ "$b" = libcinder_mono.so ]; then bad "$b" "missing"; fi
elif ! is_arm "$f" || ! file -b "$f" | grep -q 'shared object'; then
    bad "$b" "not a 32-bit ARM EABI5 shared object: $(file -b "$f")"
else
    too_new="$(readelf -V "$f" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sort -uV \
               | awk -F'[_.]' '$2 > 2 || ($2 == 2 && $3 > 23)')"
    needed="$(readelf -d "$f" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | tr '\n' ' ')"
    extra=""
    for lib in $needed; do case "$lib" in libc.so.6|libm.so.6|libdl.so.2|libpthread.so.0) ;; *) extra="$extra $lib" ;; esac; done
    [ -z "$too_new" ] || bad "$b" "needs glibc newer than the player's 2.23: $(echo $too_new)"
    [ -z "$extra" ] || bad "$b" "needs more than glibc inside a Sony service:$extra"
    [ -z "$too_new$extra" ] && good "$b" "ARM shared object, glibc <= 2.23, needs only: $needed"
fi
done

# The kernel modules (Wi-Fi, and the NW-A30 FM fix): ARM relocatable objects built for the player's exact kernel, or the
# kernel refuses them (and an insmod of the wrong one can take the radio's WMT core down with it).
for b in wifi-compat.ko wifi-cfg80211.ko wifi-mtk_wmt_wifi_soc.ko wifi-wlan_mt.ko cinder_a30fm.ko; do
    f="$DIR/$b"
    [ -f "$f" ] || continue
    if ! file -b "$f" | grep -q 'ELF 32-bit LSB relocatable, ARM'; then
        bad "$b" "not a 32-bit ARM kernel module: $(file -b "$f")"
    elif ! grep -aq 'vermagic=3.10.26 SMP preempt mod_unload ARMv7' "$f"; then
        bad "$b" "not built for the player's kernel (vermagic 3.10.26 SMP preempt mod_unload ARMv7)"
    else
        good "$b" "ARM module, vermagic 3.10.26"
    fi
done

# The parts: every file the staged list names is beside it. A dist/ from before them has no list.
if [ -f "$DIR/cinder-parts.list" ]; then
    while read -r f _; do
        case "$f" in ''|'#'*) continue ;; esac
        if [ -s "$DIR/cinder-part-$f" ]; then good "cinder-part-$f" "there"; else bad "cinder-part-$f" "missing"; continue; fi
        # A part that is code (the shaping library) is loaded into Cinder: the player's glibc,
        # nothing the app does not already load, and only its one function to be found.
        case "$f" in *.so) ;; *) continue ;; esac
        p="$DIR/cinder-part-$f"
        if ! is_arm "$p" || ! file -b "$p" | grep -q 'shared object'; then
            bad "cinder-part-$f" "not a 32-bit ARM EABI5 shared object: $(file -b "$p")"; continue
        fi
        too_new="$(readelf -V "$p" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sort -uV \
                   | awk -F'[_.]' '$2 > 2 || ($2 == 2 && $3 > 23)')"
        needed="$(readelf -d "$p" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | tr '\n' ' ')"
        extra=""
        for lib in $needed; do
            case "$lib" in libc.so.6|libm.so.6|libdl.so.2|libpthread.so.0|ld-linux-armhf.so.3|libgcc_s.so.1) ;; *) extra="$extra $lib" ;; esac
        done
        exports="$(readelf -W --dyn-syms "$p" 2>/dev/null \
                   | awk '($5 == "GLOBAL" || $5 == "WEAK") && $7 != "UND" { sub(/@.*/, "", $8); print $8 }' | tr '\n' ' ')"
        [ -z "$too_new" ] || bad "cinder-part-$f" "needs glibc newer than the player's 2.23: $(echo $too_new)"
        [ -z "$extra" ] || bad "cinder-part-$f" "needs more than glibc and libgcc_s:$extra"
        [ "$exports" = "cinder_shape " ] || bad "cinder-part-$f" "exports '$exports', not only cinder_shape"
        [ -z "$too_new$extra" ] && [ "$exports" = "cinder_shape " ] \
            && good "cinder-part-$f" "ARM shared object, glibc <= 2.23, exports cinder_shape, needs: $needed"
    done < "$DIR/cinder-parts.list"
fi

if [ "$FAIL" = 0 ]; then
    echo "ARM payload fits the player's runtime ($DIR)."
else
    echo "::error::the ARM payload in $DIR does not fit the player's runtime (see FAIL lines)"
fi
exit "$FAIL"
