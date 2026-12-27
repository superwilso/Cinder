#!/usr/bin/env bash
# Cross-build cinder-home for the NW-A50 — a real, device-loadable ARM binary.
# VERIFIED 2026-06-24: links clean, needs only GLIBC_2.4/2.17 (device is glibc 2.23), every
# undefined symbol resolves against the device libs. ~2.9 MB stripped ARM PIE.
#
# ── The three things that make this work ──────────────────────────────────────────────
# 1. ABI = libc++ (std::__1), NOT libstdc++. Sony's easel/appmgr/PlayerService symbols are
#    libc++-mangled, so the C++ shell is compiled clang -stdlib=libc++ with the device's
#    libc++ headers, and -fno-rtti (easel::ApplicationBase's typeinfo is a LOCAL symbol in
#    libeaselcore, can't be linked against; we never typeid/dynamic_cast the app).
# 2. glibc 2.23 TARGET. The device is glibc 2.23 (2016); this host's cross-gcc is glibc 2.39.
#    Linking against 2.39 emits GLIBC_2.28..2.34 symbol refs the device's ld-2.23 REFUSES.
#    Fix: a glibc-2.23 sysroot (Ubuntu-16.04 "xenial" armhf .debs) for crt + libc, forced
#    via -B<crt> and the xenial libdirs first (clang otherwise grabs the gcc-13 glibc 2.39).
# 3. The Rust render staticlib (cinder-ffi) and its bundled SQLite must ALSO be 2.23-clean:
#    - SQLite compiled against the 2.23 headers (-nostdinc -isystem <xenial>) with LFS off
#      (-DSQLITE_DISABLE_LFS) and 32-bit time (-U_TIME_BITS) so it uses stat/fcntl/time, not
#      the *_time64 / stat64 / fcntl64 symbols that DON'T EXIST in glibc 2.23.
#    - glibc223_compat.c shims stat/fstat/lstat/fstatat (+64) -> __xstat/__fxstat/... which
#      glibc 2.23 exports as @GLIBC_2.4 (it doesn't export plain stat; SQLite takes &stat).
# See README.md and the project memory for the full derivation.
#
# ── PREREQUISITES (all offline, no device, no sudo) ───────────────────────────────────
#   * clang-18 (clang++-18).
#   * libc++-18 + libc++abi-18 HEADERS. Get without sudo:
#       cd <dir> && curl -fLO https://releases.llvm.org/3.9.0/libcxx-3.9.0.src.tar.xz
#       tar xf libcxx-3.9.0.src.tar.xz
#       LIBCXX_V1=<dir>/libcxx-3.9.0.src/include
#     MUST be libc++ 3.9.0 — the device is libcxx-3.9.0 (clang 3.9, Chromium-OS, 2016) and
#     its std::function layout (24B, functor ptr @+16) differs from modern libc++; building
#     with libc++18 corrupts the CuiAppModule callbacks -> hang in OnInitialize on device.
#   * The glibc-2.23 sysroot (xenial). Get without sudo:
#       mkdir -p $DEVSYS/.. && cd <dir>
#       B=http://ports.ubuntu.com/ubuntu-ports/pool/main/g/glibc
#       curl -fLO $B/libc6-dev_2.23-0ubuntu11.3_armhf.deb
#       curl -fLO $B/libc6_2.23-0ubuntu11.3_armhf.deb
#       for d in *.deb; do dpkg-deb -x "$d" sysroot; done   # -> $DEVSYS = .../sysroot
#   * The device runtime libs are already in the repo at analysis/ramdisk/lib (libc++.so.1,
#     libcxxrt.so.1, libgcc_s.so.1, libc-2.23/ld-2.23, libpthread/libdl/libm) and the easel/
#     PlayerService libs at artifacts/rootfs_mnt/vendor/sony/lib — NO device pull needed.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# One build at a time: both channels compile into the same objects here (main.o, the cargo target),
# so a stable and a dev build side by side link each other's halves. 2026-11-11 the edge build after
# a push ran beside a dev build, and a stable cinder-home went to the player in a dev install.
exec 9>"$HERE/.build.lock"
flock 9
REPO="$HERE/.."
RAMLIB="$REPO/analysis/ramdisk/lib"               # device glibc 2.23 + libc++/libcxxrt/libgcc_s
SONYLIB="$REPO/artifacts/rootfs_mnt/vendor/sony/lib"  # easel + PlayerService
FWROOT="$REPO/artifacts/rootfs_mnt"                   # the stock rootfs (libasound in lib/)
# CINDER_STUBS=<dir>: link against stand-ins instead (tools/stubs_build.py <dir>, from the symbol
# lists in stubs/), for a machine without the firmware: CI. They carry the real libraries' names,
# versions, symbols and sizes and no code, so the link comes out the same; nothing that RUNS the
# device libraries (the qemu preflight) can use them.
if [ -n "${CINDER_STUBS:-}" ]; then
    RAMLIB="$CINDER_STUBS/ramdisk/lib"; SONYLIB="$CINDER_STUBS/vendor/sony/lib"; FWROOT="$CINDER_STUBS"
    SKIP_PREFLIGHT=1
    echo "── linking against stub libraries in $CINDER_STUBS ──"
fi
RUSTLIB="$REPO/player/target/arm-unknown-linux-gnueabihf/release"
AUDIO="$REPO/cinder-audio"
OUT="$HERE/cinder-home"

# ── build channel: `stable` (default) or `dev`. Same tree, one flag. ────────────────────────
#   stable: the lean player, no adb.
#   dev:    adds a visible "CINDER DEV" marker (cargo `dev` feature) AND the dev binary enables
#           adb at boot (guarded, dev-only) for push-and-run iteration. Both build from this tree;
#           artifacts land in dist/<channel>/ so they never clobber each other.
CHANNEL="${1:-stable}"
case "$CHANNEL" in
    stable) CARGO_FEATURES=();          CHANNEL_DEF=(); DISCOVER_MAIN=() ;;
    # dev links the discovery dump into cinder-home (auto-runs at boot); stable doesn't (the probe
    # links it in both channels regardless).
    dev)    CARGO_FEATURES=(--features dev); CHANNEL_DEF=(-DCINDER_DEV=1); DISCOVER_MAIN=("$HERE/discover.o") ;;
    *) echo "usage: build.sh [stable|dev]"; exit 1 ;;
esac
# The app: v0.5 (player/cinder-app5) into dist/<channel>/, the folders v0.4's updater knows.
# CINDER_APP=4 links v0.4's cinder-ffi instead, into dist/v4-<channel>/, for a last v0.4 fix.
# The probe keeps v0.4's library either way.
# The player's thread (player_worker.h: Sony's player is called off the screen's thread) is in every
# build but a stable v0.4; CINDER_ASYNC_PLAYER=0 or 1 says otherwise for a stable one.
case "${CINDER_APP:-5}" in
    5) APP_CRATE=cinder-app5; DIST="$HERE/dist/$CHANNEL";    ASYNC=1; CHANNEL_DEF+=(-DCINDER_APP5=1) ;;
    4) APP_CRATE=cinder-ffi;  DIST="$HERE/dist/v4-$CHANNEL"; ASYNC=0 ;;
    *) echo "CINDER_APP is 5 (default) or 4"; exit 1 ;;
esac
if [ "$CHANNEL" = dev ]; then ASYNC=1; else ASYNC="${CINDER_ASYNC_PLAYER:-$ASYNC}"; fi
echo "── CINDER build channel: $CHANNEL, v0.${CINDER_APP:-5} ──"
if [ "$ASYNC" = 1 ]; then
    CHANNEL_DEF+=(-DCINDER_ASYNC_PLAYER=1); echo "   player's thread: in this build"
else
    echo "   player's thread: not in this build"
fi

TARGET=arm-linux-gnueabihf
CXX=clang++-18
CC=arm-linux-gnueabihf-gcc

# --- configurable paths (override via env) -------------------------------------------------
: "${DEVSYS:=$HOME/toolchains/xenial-armhf-sysroot/sysroot}"   # glibc-2.23 sysroot
: "${LIBCXX_V1:=$HOME/toolchains/libcxx-3.9.0.src/include}"   # libc++ 3.9.0 headers (device ABI)
[ -f "$LIBCXX_V1/functional" ] || { echo "ERR: libc++ 3.9.0 headers not at $LIBCXX_V1 (see PREREQUISITES)"; exit 1; }
[ -d "$DEVSYS/usr/lib/arm-linux-gnueabihf" ] || { echo "ERR: glibc-2.23 sysroot not at $DEVSYS (see PREREQUISITES)"; exit 1; }

# Two parts are compiled once and kept: SQLite (by cargo) and fdk-aac (by build_fdk.sh). Neither
# notices a new compiler, and the compiler writes its version into what it makes, so after an Ubuntu
# update this build and GitHub's differed and the release was refused (v0.4.6-rc1). Make them again.
CC_STAMP="$REPO/cinder-aac/build/cc-version"
CC_NOW="$($CC --version | head -1)"
if [ "$(cat "$CC_STAMP" 2>/dev/null)" != "$CC_NOW" ]; then
    echo "── C compiler is new here ($CC_NOW): making SQLite and fdk-aac again ──"
    rm -rf "$REPO/cinder-aac/build/fdk"
    (cd "$REPO/player" && cargo clean --quiet --release --target arm-unknown-linux-gnueabihf -p libsqlite3-sys)
    mkdir -p "$REPO/cinder-aac/build"
    echo "$CC_NOW" > "$CC_STAMP"
fi

GCCINC="$($CC -print-file-name=include)"           # gcc builtin headers (stddef/stdarg)
KHDR=/usr/arm-linux-gnueabihf/include              # modern kernel uapi headers (asm/, linux/) — ABI-stable
# 2.23 header search for C: gcc builtins, then xenial glibc, then kernel uapi.
SYS223=(-nostdinc -isystem "$GCCINC" \
        -isystem "$DEVSYS/usr/include/arm-linux-gnueabihf" -isystem "$DEVSYS/usr/include" \
        -isystem "$KHDR")
# kill the cross-gcc's forced 64-bit time/offset (the device's glibc 2.23 has no time64).
T32=(-U_TIME_BITS -U_FILE_OFFSET_BITS)

INCLUDES=(-I"$HERE/src" -I"$REPO/player/cinder-ffi/include" -I"$AUDIO/include" -I"$AUDIO/src")

# The commit, "+" when the tree has changes: v0.5's About names the build (`option_env!`). Set but
# empty for a release (tools/release.sh, ci_build_payload.sh): its files are built before its commit
# exists and again after it, and must come out the same. The version names a release.
CINDER_BUILD="${CINDER_BUILD-$(git -C "$REPO" rev-parse --short HEAD 2>/dev/null)$(git -C "$REPO" diff --quiet HEAD 2>/dev/null || echo +)}"
export CINDER_BUILD
# The shaping library (player/cinder-shape), a part of its own. Before the app, which carries its
# length and checksum and opens no other.
RAMLIB="$RAMLIB" DEVSYS="$DEVSYS" bash "$HERE/tools/build_shape.sh" "$HERE/libcinder_shape.so"
CINDER_SHAPE_SUM="$(python3 "$REPO/tools/part_sum.py" "$HERE/libcinder_shape.so")"
export CINDER_SHAPE_SUM
echo "[1/4] build cinder-ffi staticlib (Rust UI + SQLite vs glibc 2.23)…"
cargo_arm() {
    ( cd "$REPO/player" && \
      CC_arm_unknown_linux_gnueabihf="$CC" \
      AR_arm_unknown_linux_gnueabihf=arm-linux-gnueabihf-ar \
      CFLAGS_arm_unknown_linux_gnueabihf="-DSQLITE_DISABLE_LFS ${T32[*]} ${SYS223[*]}" \
        cargo build --release --target arm-unknown-linux-gnueabihf "$@" "${CARGO_FEATURES[@]}" )
}
# Two calls: in one, cargo would give v0.5 the `bundled-parts` that v0.4's library has, and every
# language's words and font would be in the app again. (--no-default-features also leaves out
# `shape-linked`: the app opens the library.)
cargo_arm -p cinder-ffi
[ "$APP_CRATE" = cinder-ffi ] || cargo_arm -p "$APP_CRATE" --no-default-features

echo "[2/4] compile C++ shell + audio shim (clang/libc++, -fno-rtti)…"
# Compile against the device libc++ headers AND the glibc-2.23 C headers. We must force the
# 2.23 C headers explicitly (-nostdinc + -isystem): --sysroot alone does NOT switch them, so
# clang would otherwise use the host's glibc-2.39 stdio/stdlib whose C23 redirects pull in
# __isoc23_scanf/__isoc23_strtol — symbols that DON'T EXIST on the device's glibc 2.23.
# Order: libc++ 3.9 C++ headers, then clang's builtin headers (stddef/stdarg), then xenial
# 2.23 glibc, then kernel uapi. T32 kills the forced 64-bit time/offset.
CLANGRES="$($CXX -print-resource-dir)"
CXXINC=(-nostdinc++ -isystem "$LIBCXX_V1" \
        -nostdinc -isystem "$CLANGRES/include" -isystem "$GCCINC" \
        -isystem "$DEVSYS/usr/include/arm-linux-gnueabihf" -isystem "$DEVSYS/usr/include" \
        -isystem "$KHDR")
CXX_PIDS=()
for src in "$HERE/src/main.cpp:$HERE/main.o" \
           "$HERE/src/bt_nfc.cpp:$HERE/bt_nfc.o" \
           "$AUDIO/src/player_shim.cpp:$HERE/player_shim.o" \
           "$AUDIO/src/effect_shim.cpp:$HERE/effect_shim.o" \
           "$AUDIO/src/sound_settings_shim.cpp:$HERE/sound_settings_shim.o" \
           "$AUDIO/src/tuner_shim.cpp:$HERE/tuner_shim.o" \
           "$AUDIO/src/analyzer_shim.cpp:$HERE/analyzer_shim.o" \
           "$AUDIO/src/power_shim.cpp:$HERE/power_shim.o" \
           "$AUDIO/src/storage_shim.cpp:$HERE/storage_shim.o" \
           "$AUDIO/src/codec_shim.cpp:$HERE/codec_shim.o" \
           "$AUDIO/src/volume_shim.cpp:$HERE/volume_shim.o" \
           "$HERE/src/discover.cpp:$HERE/discover.o" \
           "$HERE/src/preload_glue.cpp:$HERE/preload_glue.o"; do
    # main.cpp keeps its clock in `long long` (now_ms): `long` is 32 bits here and wraps after
    # 24.8 days awake. Storing a time in a `long` again fails the build rather than the player.
    # The same for the parts compiled on their own.
    NARROW=(); case "${src%%:*}" in "$HERE"/src/main.cpp|"$HERE"/src/bt_nfc.cpp) NARROW=(-Werror=shorten-64-to-32) ;; esac
    # All at once (same flags, same objects); any failure stops the build after they finish.
    $CXX --target=$TARGET -stdlib=libc++ "${CXXINC[@]}" "${T32[@]}" \
         -fPIC -O2 -Wall -std=c++14 -fno-rtti "${CHANNEL_DEF[@]}" "${INCLUDES[@]}" "${NARROW[@]}" \
         -c "${src%%:*}" -o "${src##*:}" &
    CXX_PIDS+=($!)
done
for p in "${CXX_PIDS[@]}"; do wait "$p" || { echo "FAIL: C++ compile"; exit 1; }; done

echo "[3/4] compile glibc-2.23 compat shim (stat/* -> __xstat/*)…"
$CC -Os -fPIC "${T32[@]}" "${SYS223[@]}" \
    -c "$HERE/src/glibc223_compat.c" -o "$HERE/glibc223_compat.o"

echo "[4/4] link (xenial 2.23 crt forced via -B; device shared libs)…"
# crt override dir: force the xenial 2.23 start files (clang otherwise uses gcc-13/glibc-2.39).
CRT="$HERE/.crt223"; mkdir -p "$CRT"
cp -f "$DEVSYS/usr/lib/arm-linux-gnueabihf"/{Scrt1.o,crt1.o,crti.o,crtn.o} "$CRT/"
$CXX --target=$TARGET --sysroot="$DEVSYS" -B"$CRT" -nostdlib++ \
     -L"$DEVSYS/usr/lib/arm-linux-gnueabihf" -L"$DEVSYS/lib/arm-linux-gnueabihf" \
     "$HERE/main.o" "$HERE/bt_nfc.o" "$HERE/preload_glue.o" "$HERE/player_shim.o" "$HERE/effect_shim.o" "$HERE/tuner_shim.o" "$HERE/analyzer_shim.o" "$HERE/power_shim.o" "$HERE/storage_shim.o" "$HERE/codec_shim.o" "$HERE/volume_shim.o" "${DISCOVER_MAIN[@]}" "$HERE/glibc223_compat.o" \
     -L"$SONYLIB" -L"$RAMLIB" -L"$RUSTLIB" \
     -Wl,--allow-shlib-undefined -Wl,-rpath-link,"$SONYLIB:$RAMLIB" \
     -leaselcore -leaselcui -lpstcore -lappmgrservice -lPlayerServiceClient -lPlayerServiceClientUtil -lEffectCtrlDmp -lPowerMgrServiceClient \
     -lUsbDeviceAudioPlayerService -lBtCommonService -lBtTransmitterService \
     -lVolumeService \
     -l:libc++.so.1 -l:libcxxrt.so.1 "-l${APP_CRATE//-/_}" \
     "$SONYLIB/libMediaStoreServiceClient.so" \
     -l:libpthread.so.0 -l:libdl.so.2 -l:libm.so.6 \
     -o "$OUT"

gate_glibc() {  # gate_glibc <binary> : fail if it needs GLIBC newer than the device's 2.23
    local b="$1"
    local bad
    bad="$(${TARGET}-readelf -V "$b" 2>/dev/null | grep -oE 'GLIBC_[0-9.]+' | sort -uV | \
           awk -F_ '{split($2,a,"."); if (a[1]>2 || (a[1]==2 && a[2]>23)) print $0}')"
    if [ -n "$bad" ]; then echo "FAIL: $b needs GLIBC newer than device 2.23:"; echo "$bad"; exit 1; fi
    echo "OK: $(basename "$b") GLIBC needs = $(${TARGET}-readelf -V "$b" 2>/dev/null | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tr '\n' ' ')"
}

echo "── host self-tests (cinder-home/tools/*_selftest.cpp) ──"
# The pure-logic rules in src/*.h, each tested against the SAME header the device code includes.
# Why each one matters is at the top of its own test file.
bash "$HERE/tools/selftests.sh" || { echo "FAIL: host self-tests"; exit 1; }

echo "── off-device harness: boot the app against fake services ──"
# The self-tests above check RULES in isolation. This boots the real main.cpp — this exact source —
# against faked Sony service clients, a faked easel framework, a faked device filesystem and a
# virtual clock, and asserts on what it actually does: that the paired-device list and the BT
# listener are set up during bring-up, that a service which is not up yet degrades a feature rather
# than the Home app, that the idle polls back off, that a stalled bring-up does not freeze the frame
# loop or fill /contents with log lines. Thirteen scenarios, about eight seconds.
#
# It is here, and not only in CI, because build.sh is the last thing that runs before a flash and
# every defect it has found so far was a behaviour that only appears once the app is RUNNING. Needs
# python3 and a host C++ compiler; skipped rather than failed if either is missing, like the
# self-tests above.
if command -v python3 >/dev/null 2>&1 && [ -x "$HERE/harness/run.sh" ]; then
    # The shell as this build has it: v0.5's or v0.4's, with or without the player's thread.
    export CINDER_HARNESS_APP="${CINDER_APP:-5}" CINDER_HARNESS_ASYNC=""
    [ "$ASYNC" != 1 ] || CINDER_HARNESS_ASYNC=1
    # The first run's log is kept: it used to go to /dev/null and the verbose rerun passed, so the
    # one flake seen (first run after a heavy build, 10-25 and 10-26) never named its scenario. A
    # pass on the retry is a warning with that scenario named; failing twice is a real failure.
    hlog="${TMPDIR:-/tmp}/cinder-harness-first.log"
    if "$HERE/harness/run.sh" >"$hlog" 2>&1; then echo "OK: harness — all scenarios passed"
    else
        flaky="$(sed -n 's/^\([a-z0-9-]*\): FAILED$/\1/p' "$hlog" | paste -sd' ')"
        echo "harness: first run failed (${flaky:-no scenario named}); log: $hlog — retrying once"
        tail -40 "$hlog"
        if "$HERE/harness/run.sh"; then
            echo "WARN: harness flaked on the first run and passed on the retry: ${flaky:-see $hlog}"
        else echo "FAIL: off-device harness (twice)"; exit 1; fi
    fi
else echo "(skip: no python3 or no harness)"; fi

echo "── verify: device glibc compatibility gate ──"
gate_glibc "$OUT"
cp "$OUT" "$OUT.unstripped"; ${TARGET}-strip "$OUT"
echo "built: $OUT  ($(stat -c%s "$OUT") bytes)"; file "$OUT" | cut -d, -f1-3

# A size limit per channel, about 5 % over a measured build (v0.5 on 12-25: stable 9793072, dev
# 9834032; v0.4 on 12-23: stable 8883264, dev 8948928), so growth is noticed rather than shipped.
case "${DIST##*/}" in
    stable|dev)  SIZE_LIMIT=10300000 ;;
    v4-stable)   SIZE_LIMIT=9330000 ;;
    v4-dev)      SIZE_LIMIT=9400000 ;;
esac
SIZE="$(stat -c%s "$OUT")"
if [ "$SIZE" -gt "$SIZE_LIMIT" ]; then
    echo "FAIL: cinder-home is $SIZE bytes, over the ${DIST##*/} limit of $SIZE_LIMIT."
    echo "      If the growth is wanted, raise SIZE_LIMIT in cinder-home/build.sh."
    exit 1
fi
# v0.5 reads translations, fonts of other scripts and the shaping code from the parts folder: none
# may be in it.
[ "$APP_CRATE" != cinder-app5 ] || python3 "$REPO/tools/check_no_parts.py" "$OUT"

echo "[5] build cinder-probe (standalone diagnostic — no easel lifecycle, no boot impact)…"
PROBE="$HERE/cinder-probe"
# <alsa/asoundlib.h> is cinder-audio/include/alsa/, a declaration shim: no armhf libasound2-dev
# needed on the host. The DEVICE's libasound.so is what gets linked.
$CXX --target=$TARGET -stdlib=libc++ "${CXXINC[@]}" "${T32[@]}" \
     -fPIC -O2 -Wall -std=c++14 -fno-rtti "${CHANNEL_DEF[@]}" "${INCLUDES[@]}" \
     -c "$HERE/src/probe.cpp" -o "$HERE/probe.o"
# Links WITHOUT easelcore/easelcui/appmgrservice — the probe never does the app lifecycle, only
# the render/DB/PlayerService calls, so it can't register as the Home app. It DOES link pstcore
# (2026-07-27) for --pump: pst::core::Framework::Pump() drives the event looper that delivers
# binder replies, which is what the "every PlayerService out-param is stack garbage" hunt needs.
$CXX --target=$TARGET --sysroot="$DEVSYS" -B"$CRT" -nostdlib++ \
     -L"$DEVSYS/usr/lib/arm-linux-gnueabihf" -L"$DEVSYS/lib/arm-linux-gnueabihf" \
     "$HERE/probe.o" "$HERE/player_shim.o" "$HERE/effect_shim.o" "$HERE/sound_settings_shim.o" "$HERE/tuner_shim.o" "$HERE/analyzer_shim.o" "$HERE/storage_shim.o" "$HERE/codec_shim.o" "$HERE/volume_shim.o" "$HERE/discover.o" "$HERE/glibc223_compat.o" \
     -L"$SONYLIB" -L"$RAMLIB" -L"$RUSTLIB" \
     -Wl,--allow-shlib-undefined -Wl,-rpath-link,"$SONYLIB:$RAMLIB" \
     -lPlayerServiceClient -lPlayerServiceClientUtil -lpstcore -l:libc++.so.1 -l:libcxxrt.so.1 -lcinder_ffi \
     -lVolumeService \
     -lBtTransmitterService -lBtCommonService -lUsbDeviceAudioPlayerService \
     -lNfcService -lTunerPlayerService -lAudioInPlayerService \
     -lBtPlayerService \
     -lDisplayService \
     -lUsbMgrServiceFw \
     -lConnMgrService -lUsbDeviceConnectionService -lFuncMgrService \
     -lEffectCtrlDmp -lSoundServiceSettingsDmp -lMediaStoreServiceClient "$FWROOT/lib/libasound.so" \
     -l:libpthread.so.0 -l:libdl.so.2 -l:libm.so.6 \
     -o "$PROBE"
gate_glibc "$PROBE"
cp "$PROBE" "$PROBE.unstripped"; ${TARGET}-strip "$PROBE"
echo "built: $PROBE  ($(stat -c%s "$PROBE") bytes)"

# ── offline bring-up gate: construct the real device objects under qemu (no device needed) ──
# Catches std::function-ABI / ctor-signature / object-SIZE regressions BEFORE flashing.
if [ "${SKIP_PREFLIGHT:-0}" != "1" ]; then
    echo "── preflight: qemu construction gate ──"
    DEVSYS="$DEVSYS" LIBCXX_V1="$LIBCXX_V1" bash "$HERE/tools/preflight_qemu.sh"
fi

# ── recovery gate: the launcher is the one file whose bugs are UNRECOVERABLE ──────────────────
# It decides stock-vs-cinder before anything else runs, so a fault there is a boot loop with no
# way in (2026-07-26: a failed log redirect made sh exit without exec'ing → appmgr rebooted →
# wbrt restore). This drives the generated launcher through every escape and failure mode in a
# sandbox. Never ship without it green.
# Its result depends only on the launcher's source (inside install_cinderhome.sh) and the test, so
# a pass is remembered by their hash and re-run only when one changes (19 s, 11-22). CI runs it on
# every push regardless.
LT_STAMP="$HERE/build/.launcher_ok"
LT_HASH="$(cat "$HERE/deploy/install_cinderhome.sh" "$HERE/tools/test_launcher.sh" | sha256sum | cut -c1-64)"
if [ "$(cat "$LT_STAMP" 2>/dev/null)" = "$LT_HASH" ]; then
    echo "── recovery gate: launcher escape matrix — passed before with this launcher, not re-run ──"
else
    echo "── recovery gate: launcher escape matrix ──"
    if ! LT_OUT="$(bash "$HERE/tools/test_launcher.sh" 2>&1)"; then
        echo "$LT_OUT"
        echo "FAIL: launcher recovery gate — a boot-escape path is broken. NOT packing."
        exit 1
    fi
    echo "$LT_OUT" | tail -1
    mkdir -p "$HERE/build" && echo "$LT_HASH" > "$LT_STAMP"
fi

# ── stage the channel binaries into dist/<channel>/ (the two channels never clobber each other).
# pack_upg.sh <channel> packs the matching install/uninstall .UPGs alongside them.
# cinder-umount: tiny static setuid-root helper (the only privileged op capless cinder-home needs
# for USB-MSC — see src/cinder-umount.c). Built static-musl so it has no libc-version dependency;
# installed chmod 4755 root:root by install_cinderhome.sh.
echo "[6] build cinder-umount (setuid-root umount helper, static)…"
UMOUNT_CC=""
for c in arm-linux-musleabihf-gcc "$HOME/arm-linux-musleabihf-cross/bin/arm-linux-musleabihf-gcc"; do
    command -v "$c" >/dev/null 2>&1 && { UMOUNT_CC="$c"; break; }
done
[ -n "$UMOUNT_CC" ] || { echo "ERROR: arm-linux-musleabihf-gcc not found (needed for cinder-umount)"; exit 1; }
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-umount" "$HERE/src/cinder-umount.c"
echo "built: $HERE/cinder-umount ($(stat -c %s "$HERE/cinder-umount") bytes)"
# cinder-bootimg: the `kernel` option's boot-image tool (src/cinder-bootimg.c), run as root by
# deploy/cinder-kernel.sh. Static, like the helpers above.
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-bootimg" "$HERE/src/cinder-bootimg.c"
echo "built: $HERE/cinder-bootimg ($(stat -c %s "$HERE/cinder-bootimg") bytes)"

# cinder-power: third setuid-root helper — reboot(2) for Power off / Restart. Sony's own
# PowerMgrServiceClient cannot do it while Cinder is the Home app (its shutdown barrier waits on a
# service ACK we do not send: Reboot() froze the device, SetStatus(PowerOff) only slept it — see
# src/cinder-power.c). reboot(2) needs CAP_SYS_BOOT, which capless cinder-home does not have.
# Ships on BOTH channels: it backs a feature that is always on, and it widens nothing — it grants two fixed verbs, no caller-supplied paths.
echo "[6c] build cinder-power (setuid-root power helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-power" "$HERE/src/cinder-power.c"
echo "built: $HERE/cinder-power ($(stat -c %s "$HERE/cinder-power") bytes)"

# cinder-clock: fifth setuid-root helper — set the system clock and the RTC. Both settimeofday(2)
# and the RTC_SET_TIME ioctl need CAP_SYS_TIME; cinder-home runs as uid 100 (system) with an empty
# capability set. NOTHING in vendor/sony/lib exposes a clock setter (a sweep of every library's
# demangled `virtual` prototypes finds none), so the kernel is the only route. See src/cinder-clock.c.
echo "[6e] build cinder-clock (setuid-root clock helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-clock" "$HERE/src/cinder-clock.c"
echo "built: $HERE/cinder-clock ($(stat -c %s "$HERE/cinder-clock") bytes)"

# cinder-wifi: setuid-root Wi-Fi helper, the `wifi` component — loads the radio's modules, runs
# wpa_supplicant and udhcpc, and saves the network (src/cinder-wifi.c). Its modules and programs
# come from wifi/ (GPL-2.0, own LICENSE), staged below.
echo "[6e2] build cinder-wifi (setuid-root Wi-Fi helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-wifi" "$HERE/src/cinder-wifi.c"
echo "built: $HERE/cinder-wifi ($(stat -c %s "$HERE/cinder-wifi") bytes)"

# cinder-voltable: seventh setuid-root helper — install one of Sony's OUTPUT VOLUME TABLES into
# /proc/icx_audio_cxd3778gf_data/{ovt,ovt_dsd}, which are root-only. The stock A50 curve has two
# dead zones (vol 40-60 and 100-120 do nothing, measured) and coarsens toward the top where the
# volume pop is worst; the NW-WM1A table has neither problem — but it is NOT part of a stock
# player's firmware (only the A50's own 1291 tables ship), so it applies only where it has already
# been put in /system/usr/share/audio_dac. Must run every
# boot, because load_sony_driver re-applies the stock table each time. See
# analysis/RE_volume_pop.md and src/cinder-voltable.c.
echo "[6g] build cinder-voltable (setuid-root volume-table helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-voltable" "$HERE/src/cinder-voltable.c"
echo "built: $HERE/cinder-voltable ($(stat -c %s "$HERE/cinder-voltable") bytes)"

# cinder-battery: eighth setuid-root helper — READ the bq24262 charger's seven registers, which
# are root-only under /proc/regmon/bq24262/. sysfs offers four battery facts and no more (capacity,
# status, health, voltage_now); there is no fuel gauge and mt-auxadc publishes only calibration
# constants, so the charger IC is the only source for charge state, fault code, current limits and
# the battery regulation voltage. Unlike cinder-fm this does NOT widen permissions: writing this
# chip reprograms a lithium charger, so the helper reads and prints, and `value` is opened O_RDONLY.
# See src/cinder-battery.c.
echo "[6h] build cinder-battery (setuid-root charger-register reader, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-battery" "$HERE/src/cinder-battery.c"
echo "built: $HERE/cinder-battery ($(stat -c %s "$HERE/cinder-battery") bytes)"

# cinder-fm: sixth setuid-root helper — chmod 0666 on /proc/regmon/Si4708icx/{target,value}, the
# two kernel files through which Sony's own driver publishes the FM tuner's registers. That is what
# gives the radio a real signal meter, a one-second band scan and the chip's hardware seek; Sony's
# TunerPlayerService can provide none of them (GetSignalLevel is a constant 1, StartAutoTuning is a
# 48-byte stub). See src/cinder-fm.c and analysis/RE_fm_tuner.md.
echo "[6f] build cinder-fm (setuid-root FM register helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-fm" "$HERE/src/cinder-fm.c"
echo "built: $HERE/cinder-fm ($(stat -c %s "$HERE/cinder-fm") bytes)"

# cinder-msc: fourth setuid-root helper — the USB mass-storage handoff. BOTH privileged steps are
# root-only on this device (the LUN backing-file write opens the block device in the caller's
# credentials, and sys.sony.config is refused for uid system), which is why MSC never worked from
# capless cinder-home. Ships on BOTH channels — MSC is how the user gets files onto the device.
echo "[6d] build cinder-msc (setuid-root USB-MSC helper, static)…"
"$UMOUNT_CC" -static -Os -Wall -o "$HERE/cinder-msc" "$HERE/src/cinder-msc.c"
echo "built: $HERE/cinder-msc ($(stat -c %s "$HERE/cinder-msc") bytes)"

# libcinder_mono.so: system-wide mono, LD_PRELOADed into Sony's SoundServiceFw (src/cinder-mono.c).
# NOT a helper binary and NOT static: it is loaded into a Sony process, so it links against the
# device's own glibc 2.23 (RAMLIB) with nothing else — no libc++, no Rust. Host- and qemu-tested by
# tools/test_mono_shim.sh; the sums by tools/mono_selftest.cpp.
echo "[6i] build libcinder_mono.so (mono shim for SoundServiceFw, glibc 2.23)…"
$CC -O2 -Wall -shared -fPIC "${T32[@]}" "${SYS223[@]}" -I"$HERE/src" -Wl,-soname,libcinder_mono.so \
    -o "$HERE/libcinder_mono.so" "$HERE/src/cinder-mono.c" \
    -nostdlib -L"$RAMLIB" -l:libc.so.6 -l:libdl.so.2 -l:libpthread.so.0 "$($CC -print-libgcc-file-name)"
gate_glibc "$HERE/libcinder_mono.so"
echo "built: $HERE/libcinder_mono.so ($(stat -c %s "$HERE/libcinder_mono.so") bytes)"

# cinder-hagowrap: the per-service preload for a player with no Wampy (src/cinder-hagowrap.c).
# Static musl like the helpers, and held to -Werror: it stands in front of every Sony service.
# Shipped as the `preload` component, off by default, together with the boot guard it is never
# installed without (deploy/cinder-preload.sh, deploy/cinder-guard.sh). Host cases:
# tools/test_hagowrap.sh, tools/test_preload.sh, tools/test_guard.sh.
echo "[6j] build cinder-hagowrap (hagodaemon wrapper, static)…"
"$UMOUNT_CC" -static -Os -Wall -Wextra -Werror -o "$HERE/cinder-hagowrap" "$HERE/src/cinder-hagowrap.c"
echo "built: $HERE/cinder-hagowrap ($(stat -c %s "$HERE/cinder-hagowrap") bytes)"

# libcinder_atrac.so: ATRAC on any region, the `atrac` component (src/cinder-atrac.c). Loaded into
# Sony's MediaStoreService/PlayerService process by cinder-hagowrap. One function, no libc.
echo "[6l] build libcinder_atrac.so (ATRAC switch for PlayerService)…"
$CC -O2 -Wall -Werror -shared -fPIC -nostdlib -Wl,-soname,libcinder_atrac.so \
    -o "$HERE/libcinder_atrac.so" "$HERE/src/cinder-atrac.c"
echo "built: $HERE/libcinder_atrac.so ($(stat -c %s "$HERE/libcinder_atrac.so") bytes)"

# libcinder_fmrec.so: FM recording on the jack, the `fmrec` component (src/cinder-fmrec.c). Loaded
# into Sony's AudioInPlayerService by cinder-hagowrap; same terms as the mono shim (device glibc,
# nothing else). The WAV writer it shares with cinder-home is tested by tools/test_fmrec.sh.
echo "[6m] build libcinder_fmrec.so (FM recorder for AudioInPlayerService, glibc 2.23)…"
$CC -O2 -Wall -Werror -shared -fPIC "${T32[@]}" "${SYS223[@]}" -I"$HERE/src" -Wl,-soname,libcinder_fmrec.so \
    -o "$HERE/libcinder_fmrec.so" "$HERE/src/cinder-fmrec.c" \
    -nostdlib -L"$RAMLIB" -l:libc.so.6 -l:libdl.so.2 "$($CC -print-libgcc-file-name)"
gate_glibc "$HERE/libcinder_fmrec.so"
echo "built: $HERE/libcinder_fmrec.so ($(stat -c %s "$HERE/libcinder_fmrec.so") bytes)"

# libcinder_btwatch.so: opens AVRCP when Sony's stack linked A2DP without it (src/cinder-btwatch.c).
# Loaded into the Bluetooth service by cinder-hagowrap as BtCommonService.2.so; ships with `preload`.
echo "[6n] build libcinder_btwatch.so (AVRCP watcher for the Bluetooth service, glibc 2.23)…"
$CC -O2 -Wall -Werror -shared -fPIC "${T32[@]}" "${SYS223[@]}" -Wl,-soname,libcinder_btwatch.so \
    -o "$HERE/libcinder_btwatch.so" "$HERE/src/cinder-btwatch.c" \
    -nostdlib -L"$RAMLIB" -l:libc.so.6 -l:libdl.so.2 -l:libpthread.so.0 "$($CC -print-libgcc-file-name)"
gate_glibc "$HERE/libcinder_btwatch.so"
echo "built: $HERE/libcinder_btwatch.so ($(stat -c %s "$HERE/libcinder_btwatch.so") bytes)"

# libcinder_pathwatch.so: holds PathMgr's route on Bluetooth while Cinder's own Bluetooth stack runs
# (src/cinder-pathwatch.c, Phase 4a). Loaded into PathMgrServiceFw by cinder-hagowrap; ships with `preload`.
echo "[6o] build libcinder_pathwatch.so (route hold for PathMgrServiceFw, glibc 2.23)…"
$CC -O2 -Wall -Werror -shared -fPIC "${T32[@]}" "${SYS223[@]}" -Wl,-soname,libcinder_pathwatch.so \
    -o "$HERE/libcinder_pathwatch.so" "$HERE/src/cinder-pathwatch.c" \
    -nostdlib -L"$RAMLIB" -l:libc.so.6 -l:libdl.so.2 -l:libpthread.so.0 "$($CC -print-libgcc-file-name)"
gate_glibc "$HERE/libcinder_pathwatch.so"
echo "built: $HERE/libcinder_pathwatch.so ($(stat -c %s "$HERE/libcinder_pathwatch.so") bytes)"

# cinder-aac/: AAC Bluetooth transmit and SBC XQ, the `bt-aac` component (deploy/components.conf).
# Loaded into the Bluetooth service by cinder-hagowrap, so it needs the `preload` component on the
# player. Its own build scripts, because the encoder (fdk-aac, fetched on first build) is C++.
AAC_DIR="$REPO/cinder-aac"
echo "[6k] build cinder-aac…"
FW="$FWROOT" RAMLIB="$RAMLIB" DEVSYS="$DEVSYS" bash "$AAC_DIR/build.sh"
RAMLIB="$RAMLIB" DEVSYS="$DEVSYS" bash "$AAC_DIR/build_fdk.sh"

mkdir -p "$DIST"
cp -f "$OUT" "$DIST/cinder-home"
# The parts (deploy/parts.list): the installer puts the ticked ones on the player, from this list.
cp -f "$HERE/deploy/parts.list" "$DIST/cinder-parts.list"
while read -r f _; do
    case "$f" in ''|'#'*) continue ;; esac
    for src in "$REPO/player/cinder-ui/locales/$f" "$REPO/player/cinder-ui/assets/fonts/$f" \
               "$REPO/player/cinder-ui/assets/fonts/script/$f" "$REPO/player/cinder-ui/assets/$f" "$HERE/$f"; do
        [ -f "$src" ] && break
    done
    cp -f "$src" "$DIST/cinder-part-$f"
done < "$HERE/deploy/parts.list"
# cinder-signature.sh: the on-device audio "sound signature" switcher (3-byte HAL patch — see
# analysis/RE_walkmanone_extract.md). A plain script, not a compiled helper, so it just gets copied.
cp -f "$HERE/deploy/cinder-signature.sh" "$DIST/cinder-signature.sh"
# cinder-chain.sh: the same kind of thing for the effect chain (Clear Bass on Walkman One).
cp -f "$HERE/deploy/cinder-chain.sh" "$DIST/cinder-chain.sh"
# The component selection. Generated by tools/configure.sh; created at defaults on first build so
# a plain `build.sh` still produces a complete, installable staging set.
[ -f "$DIST/cinder_components.conf" ] || bash "$HERE/tools/configure.sh" "$CHANNEL" --defaults -o "$DIST/cinder_components.conf" >/dev/null
cp -f "$HERE/cinder-umount" "$DIST/cinder-umount"
cp -f "$HERE/cinder-power" "$DIST/cinder-power"
cp -f "$HERE/cinder-clock" "$DIST/cinder-clock"
cp -f "$HERE/cinder-msc" "$DIST/cinder-msc"
cp -f "$HERE/libcinder_mono.so" "$DIST/libcinder_mono.so"
cp -f "$HERE/libcinder_atrac.so" "$DIST/libcinder_atrac.so"
cp -f "$HERE/libcinder_fmrec.so" "$DIST/libcinder_fmrec.so"
cp -f "$HERE/libcinder_btwatch.so" "$DIST/libcinder_btwatch.so"
cp -f "$HERE/libcinder_pathwatch.so" "$DIST/libcinder_pathwatch.so"
cp -f "$HERE/cinder-hagowrap" "$DIST/cinder-hagowrap"
cp -f "$HERE/deploy/cinder-guard.sh" "$DIST/cinder-guard.sh"
cp -f "$HERE/deploy/cinder-preload.sh" "$DIST/cinder-preload.sh"
cp -f "$HERE/deploy/cinder-fastboot.sh" "$DIST/cinder-fastboot.sh"
# The `kernel` option: Cinder's kernel (kernel/, GPL-2.0, built from Sony's source), the tool that
# puts it into the player's own boot image, and the script that installs and removes it. The kernel
# builds only where Sony's tree is (cinder-llusbdac's work/), so a build without it offers no kernel.
cp -f "$HERE/cinder-bootimg" "$DIST/cinder-bootimg"
cp -f "$HERE/deploy/cinder-kernel.sh" "$DIST/cinder-kernel.sh"
{ [ -s "$REPO/kernel/out/zImage" ] && [ -s "$REPO/kernel/out/cinder_a30fm.ko" ]; } \
    || bash "$REPO/kernel/build.sh" >/dev/null 2>&1 || true
if [ -s "$REPO/kernel/out/zImage" ]; then
    cp -f "$REPO/kernel/out/zImage" "$DIST/cinder-kernel"
else
    rm -f "$DIST/cinder-kernel"
    echo "WARN: kernel/out/zImage is missing (needs Sony's kernel tree and lzop) — no kernel in this build."
fi
# The NW-A30 FM fix (kernel/modules/cinder_a30fm.c), built by the same kernel/build.sh; ships with
# `fm`, installed on an A30 only. Not required: no kernel tree, no module, and an A30 keeps the slow scan.
if [ -s "$REPO/kernel/out/cinder_a30fm.ko" ]; then
    cp -f "$REPO/kernel/out/cinder_a30fm.ko" "$DIST/cinder_a30fm.ko"
else
    rm -f "$DIST/cinder_a30fm.ko"
fi
cp -f "$AAC_DIR/build/libcinder_aac.so" "$DIST/libcinder_aac.so"
cp -f "$AAC_DIR/build/libfdk-aac-enc.so" "$DIST/libfdk-aac-enc.so"
cp -f "$HERE/cinder-fm" "$DIST/cinder-fm"
cp -f "$HERE/cinder-voltable" "$DIST/cinder-voltable"
cp -f "$HERE/cinder-battery" "$DIST/cinder-battery"
cp -f "$HERE/cinder-wifi" "$DIST/cinder-wifi"
# wifi/: the four kernel modules (built from Sony's GPL kernel tree, which most clones do not have)
# and the static wpa_supplicant/wpa_cli/iw. Built when missing and the inputs are here; otherwise
# skipped, and the installer leaves the `wifi` option out (installer/build.rs: not required).
WIFI_DIR="$REPO/wifi"
WIFI_KO="compat.ko cfg80211.ko mtk_wmt_wifi_soc.ko wlan_mt.ko"
WIFI_BIN="wpa_supplicant wpa_cli iw curl cacert.pem shairport-sync openssl"
WIFI_SH="wifi-up.sh wifi-down.sh dhcp.sh"
# The AirPlay 2 receiver and nqptp (wifi/build-airplay2.sh, which needs autoconf, automake and
# libtool): staged when built, never required — without them the option installs and runs AirPlay 1.
WIFI_OPT="shairport-sync-ap2 nqptp"
echo "[6n] stage wifi…"
for f in $WIFI_KO; do
    [ -s "$WIFI_DIR/out/$f" ] || { bash "$WIFI_DIR/build.sh" >/dev/null 2>&1 || true; break; }
done
for f in $WIFI_BIN; do
    [ -s "$WIFI_DIR/out/$f" ] || { bash "$WIFI_DIR/build-userland.sh" >/dev/null 2>&1 || true; break; }
done
wifi_ok=1
for f in $WIFI_KO $WIFI_BIN; do [ -s "$WIFI_DIR/out/$f" ] || wifi_ok=0; done
if [ "$wifi_ok" = 1 ]; then
    for f in $WIFI_KO $WIFI_BIN; do cp -f "$WIFI_DIR/out/$f" "$DIST/wifi-$f"; done
    for f in $WIFI_SH cinder_radio.txt; do cp -f "$WIFI_DIR/device/$f" "$DIST/wifi-$f"; done
    for f in $WIFI_OPT; do
        [ -s "$WIFI_DIR/out/$f" ] || { bash "$WIFI_DIR/build-airplay2.sh" >/dev/null 2>&1 || true; break; }
    done
    for f in $WIFI_OPT; do
        if [ -s "$WIFI_DIR/out/$f" ]; then cp -f "$WIFI_DIR/out/$f" "$DIST/wifi-$f"; else rm -f "$DIST/wifi-$f"; fi
    done
    # The radio's AAC decoder (cinder-aac/build_fdk.sh: fdk-aac 2.0.3) rides with the Wi-Fi option,
    # whose features are its only users; without it the radio falls back to the firmware's.
    cp -f "$AAC_DIR/build/libfdk-aac-dec.so" "$DIST/wifi-libfdk-aac-dec.so"
    echo "staged wifi -> $DIST/wifi-*"
else
    rm -f "$DIST"/wifi-*
    echo "WARN: wifi/out is incomplete (needs Sony's kernel tree and the musl toolchain) — no wifi in this build."
fi
# cinder-probe, the RE workbench, ships on the DEV channel only: nothing on a stable player (no adb)
# can run it, and it was 48% of the stable payload.
if [ "$CHANNEL" = "dev" ]; then
    cp -f "$HERE/cinder-probe" "$DIST/cinder-probe"
else
    rm -f "$DIST/cinder-probe"
fi
echo "staged $CHANNEL binaries -> $DIST/"
echo "── done ($CHANNEL). next: bash tools/pack_upg.sh $CHANNEL ──"
