#!/usr/bin/env bash
# build_shape.sh OUT.so [cargo feature] — player/cinder-shape as libcinder_shape.so for the player: glibc 2.23,
# one function visible. build.sh calls it before the app, which carries its checksum.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="$(realpath -m "$1")"; FEATURE="${2:-}"
: "${DEVSYS:=$HOME/toolchains/xenial-armhf-sysroot/sysroot}"
: "${RAMLIB:=$REPO/analysis/ramdisk/lib}"
T=arm-linux-gnueabihf; TRIPLE=arm-unknown-linux-gnueabihf
( cd "$REPO/player" && cargo rustc -p cinder-shape --profile shape --target $TRIPLE \
    ${FEATURE:+--features "$FEATURE"} --crate-type staticlib )
$T-gcc -shared -nostdlib -Wl,-soname,libcinder_shape.so -Wl,--gc-sections -Wl,-u,cinder_shape \
    ${FEATURE:+-Wl,-u,cinder_shape_panic_test} \
    -Wl,--version-script=<(echo '{ global: cinder_shape*; local: *; };') -Wl,--no-undefined \
    -o "$OUT" "${CARGO_TARGET_DIR:-$REPO/player/target}/$TRIPLE/shape/libcinder_shape.a" \
    -L"$RAMLIB" -l:libgcc_s.so.1 -l:libm.so.6 -l:libpthread.so.0 -l:libc.so.6 -l:ld-linux-armhf.so.3 \
    "$DEVSYS/usr/lib/$T/libc_nonshared.a" "$($T-gcc -print-libgcc-file-name)"
$T-strip "$OUT"
echo "built: $OUT ($(stat -c%s "$OUT") bytes)"
