#!/usr/bin/env bash
# test_shape_lib.sh — libcinder_shape.so with a panic built in: on the PC, and under qemu with the player's own glibc.
# Both have to catch the panic, refuse what is not text or not a font, and give the same glyphs.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; REPO="$HERE/../.."
RAMLIB="${RAMLIB:-$REPO/analysis/ramdisk/lib}"; DEVSYS="${DEVSYS:-$HOME/toolchains/xenial-armhf-sysroot/sysroot}"
export RAMLIB DEVSYS CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$REPO/player/target}/shape-test"
F="$REPO/player/cinder-ui/assets/fonts/script"
FONTS=("$F/NotoSansArabic-Regular.ttf" "$F/NotoSansHebrew-Regular.ttf" "$F/NotoSansDevanagari-Regular.ttf")
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
( cd "$REPO/player" && cargo rustc -q -p cinder-shape --profile shape --features panic-test --crate-type cdylib )
cc -O1 -Wall -o "$W/pc" "$HERE/shape_lib_test.c" -ldl
"$W/pc" "$CARGO_TARGET_DIR/shape/libcinder_shape.so" "${FONTS[@]}" > "$W/pc.txt" 2>/dev/null
check() {  # check NAME FILE
    [ "$(grep -c '^panic caught: -1$' "$2")" = 3 ] || { echo "FAIL $1: a panic was not caught"; exit 1; }
    grep -q '^not UTF-8: -1$' "$2" && grep -q '^not a font: -1$' "$2" || { echo "FAIL $1: took bad input"; exit 1; }
    ! grep -q FAIL "$2" || { grep FAIL "$2"; exit 1; }
    [ "$(grep -c '^line .: [1-9]' "$2")" = 5 ] || { echo "FAIL $1: a line was not shaped"; exit 1; }
}
check PC "$W/pc.txt"; echo "shape library: ok on the PC"
QEMU="$(command -v qemu-armhf-static || command -v qemu-arm-static || true)"
if [ -z "$QEMU" ] || [ ! -d "$DEVSYS/usr/include" ] || [ ! -f "$RAMLIB/libc.so.6" ] || ! command -v arm-linux-gnueabihf-gcc >/dev/null; then
    echo "shape library under qemu: skipped (cross toolchain, device libs or qemu not present)"; exit 0
fi
CC=arm-linux-gnueabihf-gcc; CRT="$DEVSYS/usr/lib/arm-linux-gnueabihf"
mkdir -p "$W/sr/lib"; cp -a "$RAMLIB"/. "$W/sr/lib/"
bash "$HERE/build_shape.sh" "$W/sr/lib/libcinder_shape.so" panic-test >/dev/null 2>&1
$CC -O1 -nostdinc -isystem "$($CC -print-file-name=include)" -isystem "$DEVSYS/usr/include/arm-linux-gnueabihf" \
    -isystem "$DEVSYS/usr/include" -U_TIME_BITS -U_FILE_OFFSET_BITS -nostdlib -o "$W/sr/t" \
    "$CRT/crt1.o" "$CRT/crti.o" "$HERE/shape_lib_test.c" -L"$RAMLIB" -l:libdl.so.2 -l:libc.so.6 \
    "$CRT/libc_nonshared.a" "$($CC -print-libgcc-file-name)" "$CRT/crtn.o"
timeout 60 "$QEMU" -L "$W/sr" -E LD_LIBRARY_PATH=/lib "$W/sr/t" /lib/libcinder_shape.so "${FONTS[@]}" > "$W/arm.txt" 2>/dev/null
check "device (qemu)" "$W/arm.txt"
cmp "$W/pc.txt" "$W/arm.txt" || { echo "FAIL: the PC and the player shape differently"; exit 1; }
echo "shape library: ok with the player's glibc, the same glyphs as on the PC"
