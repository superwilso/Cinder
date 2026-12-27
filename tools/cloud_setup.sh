#!/usr/bin/env bash
# Everything `cinder-home/build.sh stable` and `tools/release.sh` need, installed into a fresh
# Linux container (Ubuntu 24.04, root, internet). Idempotent: a second run skips what is there.
#
#   bash tools/cloud_setup.sh          (from the repo root, or anywhere — it finds the repo)
#
# What it fetches, and from where:
#   * apt: the ARM gcc cross tools, kernel uapi headers, qemu (preflight gate), 7z + cpio (unpacking)
#   * libc++ 3.9.0 headers (llvm.org) and the glibc-2.23 xenial armhf sysroot (ports.ubuntu.com)
#     -> ~/toolchains, the default paths build.sh looks in
#   * the musl cross compiler (musl.cc) for the static setuid helpers -> ~/toolchains, on PATH
#   * rustc 1.95.0 + rust-src + the ARM target: the version the committed v0.3.16 payload was built
#     with (its .comment section), so a release from here is not a compiler upgrade by accident
#   * Sony's stock NW-A50 1.02 firmware, from Sony's own update server. The Mac .dmg, not the .exe:
#     the .exe is a Windows self-extractor nothing on Linux opens, the .dmg is a disk image 7z reads,
#     with NW_WM_FW.UPG inside as a plain file. Unpacked into the two places build.sh links against:
#     artifacts/rootfs_mnt (sector 6, the rootfs) and analysis/ramdisk (sector 2's boot ramdisk).
#     Both are gitignored: Sony's binaries are fetched, never committed.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TC="$HOME/toolchains"
UPG_SHA=01df80bd560854cf6156dde5457bd385b7d0b40033790286546924abda7b8af7   # NW-A50 1.02
# fetch FILE URL SHA256: over HTTPS, and nothing is unpacked or run that is not the file we know.
fetch() {
    curl -fsSL --proto '=https' -o "$1" "$2"
    echo "$3  $1" | sha256sum -c --quiet
}
log() { printf '[cloud_setup] %s\n' "$*"; }
mkdir -p "$TC"
DL="$(mktemp -d)"
trap 'rm -rf "$DL"' EXIT

RB_REV=9936d93fea727642692957ff4d1eb5cde6fa1e50
log "apt packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq gcc-arm-linux-gnueabihf binutils-arm-linux-gnueabihf \
    linux-libc-dev-armhf-cross qemu-user-static p7zip-full cpio libcrypto++-dev >/dev/null

if [ ! -f "$TC/libcxx-3.9.0.src/include/functional" ]; then
    log "libc++ 3.9.0 headers"
    fetch "$DL/libcxx.tar.xz" https://releases.llvm.org/3.9.0/libcxx-3.9.0.src.tar.xz \
        d0b38d51365c6322f5666a2a8105785f2e114430858de4c25a86b49f227f5b06
    tar xJf "$DL/libcxx.tar.xz" -C "$TC"
fi

SYSROOT="$TC/xenial-armhf-sysroot"
if [ ! -d "$SYSROOT/sysroot/usr/lib/arm-linux-gnueabihf" ]; then
    log "glibc 2.23 sysroot"
    mkdir -p "$SYSROOT"
    B=https://ports.ubuntu.com/ubuntu-ports/pool/main/g/glibc
    fetch "$DL/libc6-dev.deb" "$B/libc6-dev_2.23-0ubuntu11.3_armhf.deb" \
        ac50323a473234365ccec0713594936d93158f85ef80cef530e1bcebd3e8c870
    fetch "$DL/libc6.deb" "$B/libc6_2.23-0ubuntu11.3_armhf.deb" \
        eaa2753c2ad57c293f2c74e5edcd8363f17ad5d6daa06017f0d7711f973dcaec
    for d in libc6-dev libc6; do dpkg-deb -x "$DL/$d.deb" "$SYSROOT/sysroot"; done
fi

if [ ! -x "$TC/arm-linux-musleabihf-cross/bin/arm-linux-musleabihf-gcc" ]; then
    log "musl cross compiler"
    fetch "$DL/musl.tgz" https://musl.cc/arm-linux-musleabihf-cross.tgz \
        11e155a090789c854afb5d91e57c81f441ccdb92f7f277789c3a6d5884a68e58
    tar xzf "$DL/musl.tgz" -C "$TC"
fi
# Every later shell (the Bash tool reads the profile) finds it.
grep -qs musleabihf-cross /etc/profile.d/cinder-toolchain.sh \
    || echo "export PATH=\"$TC/arm-linux-musleabihf-cross/bin:\$PATH\"" > /etc/profile.d/cinder-toolchain.sh
grep -qs cinder-toolchain "$HOME/.bashrc" || echo ". /etc/profile.d/cinder-toolchain.sh" >> "$HOME/.bashrc"

log "rust 1.95.0 (+ rust-src, ARM target)"
if ! command -v rustup >/dev/null; then
    fetch "$DL/rustup-init" \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
    chmod +x "$DL/rustup-init"
    "$DL/rustup-init" -y -q --profile minimal
fi
. "$HOME/.cargo/env"
rustup -q toolchain install 1.95.0 --profile minimal --component rust-src \
    --target arm-unknown-linux-gnueabihf

if [ ! -f "$REPO/artifacts/rootfs_mnt/vendor/sony/lib/libeaselcore.so" ] \
   || [ ! -f "$REPO/analysis/ramdisk/lib/libcxxrt.so.1" ]; then
    WORK="$(mktemp -d)"
    UPG="$REPO/artifacts/stock/NW_WM_FW.UPG"
    mkdir -p "$REPO/artifacts/stock"
    if [ ! -f "$UPG" ]; then
        log "Sony stock firmware 1.02 (Mac image, 119 MB)"
        curl -fsSL -o "$WORK/fw.dmg" https://walkman.update.sony.net/fw/pc/A50/J/NW-A50_V1_02.dmg
        7z e -y -o"$WORK" "$WORK/fw.dmg" '*/NW_WM_FW.UPG' -r >/dev/null
        mv "$WORK/NW_WM_FW.UPG" "$UPG"
    fi
    echo "$UPG_SHA  $UPG" | sha256sum -c --quiet

    if [ ! -x "$REPO/artifacts/upgtool" ]; then
        log "upgtool (Rockbox nwztools)"
        RB="$REPO/artifacts/repos/rockbox"
        # One known commit: this is compiled and run.
        [ -d "$RB/.git" ] || { git init -q "$RB" && git -C "$RB" sparse-checkout set utils/nwztools; }
        git -C "$RB" fetch -q --depth=1 --filter=blob:none https://github.com/Rockbox/rockbox "$RB_REV"
        git -C "$RB" checkout -q "$RB_REV"
        make -s -C "$RB/utils/nwztools/upgtools" >/dev/null
        cp "$RB/utils/nwztools/upgtools/upgtool" "$REPO/artifacts/upgtool"
    fi

    log "unpacking: rootfs -> artifacts/rootfs_mnt, ramdisk -> analysis/ramdisk"
    "$REPO/artifacts/upgtool" -e -m nw-a50 -z 6 -o "$WORK/" "$UPG" >/dev/null
    rm -rf "$REPO/artifacts/rootfs_mnt" "$REPO/analysis/ramdisk"
    7z x -y -o"$REPO/artifacts/rootfs_mnt" "$WORK/6.bin" >/dev/null
    # Sector 2 is an Android boot image; its ramdisk carries a 512-byte MediaTek header before the gzip.
    python3 -I - "$WORK/2.bin" "$WORK/ramdisk.img" <<'EOF'
import struct, sys
d = open(sys.argv[1], "rb").read()
assert d[:8] == b"ANDROID!", "sector 2 is not a boot image"
ks, _, rs, _, _, _, _, ps = struct.unpack("<8I", d[8:40])
r0 = ps + (ks + ps - 1) // ps * ps
open(sys.argv[2], "wb").write(d[r0 + 512:r0 + rs])
EOF
    mkdir -p "$REPO/analysis/ramdisk"
    (cd "$REPO/analysis/ramdisk" && zcat "$WORK/ramdisk.img" | cpio -idm --quiet)
    rm -rf "$WORK"
fi

log "done. Build with:  RUSTUP_TOOLCHAIN=1.95.0 bash cinder-home/build.sh stable"
