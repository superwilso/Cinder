#!/usr/bin/env bash
# sign_release.sh — sign what a release installs, so a player can refuse anything else.
#
#   tools/sign_release.sh setup     make your key (once): asks for a password, writes the public half
#   tools/sign_release.sh sign      sign cinder-home/dist/PAYLOAD.sha256 (tools/release.sh runs this)
#   tools/sign_release.sh check     is the signature there, and right?
#   tools/sign_release.sh --selftest
#
# WHAT IS SIGNED. PAYLOAD.sha256: the release's tag and the SHA-256 of every file it puts on a
# player, written by tools/release.sh from the maintainer's own build. The player's Wi-Fi update
# (player/cinder-core/src/net/update.rs) takes a release only if this signature is right, the tag is
# the one it asked for, and every file matches the list.
#
# WHY A KEY THAT NEVER GOES TO GITHUB. The checksums and the build attestation both come from GitHub,
# so whoever can publish there can replace them with the files. The private key stays on the
# maintainer's computer, locked with a password: no secret in Actions, none in the tree.
#
# LOSING THE KEY. Players keep refusing Wi-Fi updates until a build with a new public key is installed
# from a computer. Nothing else breaks. Keep a copy of the key file somewhere safe.
set -euo pipefail
cd "$(dirname "$0")/.."

LIST="${CINDER_SIGN_LIST:-cinder-home/dist/PAYLOAD.sha256}"
SIG="$LIST.sig"
KEY="${CINDER_RELEASE_KEY:-$HOME/.config/cinder/release-key.pem}"
PUB="${CINDER_RELEASE_PUB:-player/cinder-core/src/net/release_key.pem}"

die() { printf '\033[1;31m✗ %s\033[0m\n' "$*" >&2; [ -n "${GITHUB_ACTIONS:-}" ] && echo "::error::$*"; exit 1; }
ok()  { printf '\033[1;32m✓\033[0m %s\n' "$*"; }
has_pub() { grep -q 'BEGIN PUBLIC KEY' "$PUB" 2>/dev/null; }
good() { openssl pkeyutl -verify -rawin -pubin -inkey "$PUB" -in "$LIST" -sigfile "$SIG" >/dev/null 2>&1; }

setup() {
    [ ! -e "$KEY" ] || die "$KEY already exists. A new key would lock out every player that has the old one"
    has_pub && die "$PUB already holds a public key, but its private half is not at $KEY. Put your copy back there"
    mkdir -p "$(dirname "$KEY")"
    # Into a temporary name first: a mistyped password must not leave half a key behind.
    ( umask 077; openssl genpkey -algorithm ed25519 -aes256 -out "$KEY.new" ) || { rm -f "$KEY.new"; die "no key was made"; }
    echo "Your password once more, to read the public half:"
    openssl pkey -in "$KEY.new" -pubout -out "$PUB.new" || { rm -f "$KEY.new" "$PUB.new"; die "no key was made"; }
    mv "$KEY.new" "$KEY"
    mv "$PUB.new" "$PUB"
    ok "private key: $KEY   (keep a copy somewhere safe; never commit it)"
    ok "public key:  $PUB   (commit this one)"
}

sign() {
    has_pub || die "no release key yet. Run: bash tools/sign_release.sh setup"
    if good; then ok "the payload list is already signed"; return; fi
    [ -f "$KEY" ] || die "the release key is not at $KEY"
    echo "Signing $LIST with your release key:"
    openssl pkeyutl -sign -rawin -inkey "$KEY" -in "$LIST" -out "$SIG.new" || { rm -f "$SIG.new"; die "not signed"; }
    mv "$SIG.new" "$SIG"
    good || die "the signature does not match $PUB: $KEY is not the key players know"
    ok "signed: $SIG"
}

check() {
    has_pub || die "$PUB holds no public key"
    [ -f "$SIG" ] || die "$LIST is not signed (tools/release.sh signs it)"
    good || die "$SIG does not match $LIST: players would refuse this release"
    ok "the payload list is signed with the release key"
}

# Its own keys and list in a temporary folder. The key has no password there, so nothing asks for one;
# the owner's key is never read.
selftest() {
    local d me; d="$(mktemp -d)"; me="$PWD/tools/sign_release.sh"
    trap 'rm -rf "$d"' RETURN
    export CINDER_SIGN_LIST="$d/list" CINDER_RELEASE_KEY="$d/k/key.pem" CINDER_RELEASE_PUB="$d/pub.pem"
    unset GITHUB_ACTIONS
    refuses() { if bash "$me" "$2" >/dev/null 2>&1; then die "selftest: $1"; fi; }
    printf 'tag v1.0.0\n' >"$d/list"; echo "not set up" >"$d/pub.pem"
    refuses "signed with no key" sign
    refuses "checked with no key" check
    ( umask 077; mkdir -p "$d/k"; openssl genpkey -algorithm ed25519 -out "$d/k/key.pem" 2>/dev/null )
    refuses "setup replaced a key" setup
    openssl pkey -in "$d/k/key.pem" -pubout -out "$d/pub.pem"
    refuses "an unsigned list passed" check
    bash "$me" sign >/dev/null; bash "$me" check >/dev/null
    printf 'tag v1.0.1\n' >"$d/list"
    refuses "a changed list passed" check
    openssl genpkey -algorithm ed25519 -out "$d/k/key.pem" 2>/dev/null
    refuses "signed with a key players do not know" sign
    rm "$d/k/key.pem"
    refuses "setup replaced a public key whose private half is elsewhere" setup
    ok "sign_release selftest"
}

case "${1:-}" in
    setup) setup ;;
    sign) sign ;;
    check) check ;;
    --selftest) selftest ;;
    *) echo "usage: bash tools/sign_release.sh setup|sign|check|--selftest" >&2; exit 2 ;;
esac
