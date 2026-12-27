#!/usr/bin/env bash
# test_parts_files.sh — tests as the player builds the app: without `bundled-parts` and
# `shape-linked`, every language's words and fonts read from a folder of parts, and the shaping
# library opened from it (this machine's build).
#
#   tools/test_parts_files.sh        cinder-ui's own tests and the no-parts one (CI)
#   tools/test_parts_files.sh all    all of cinder-ui's and v0.5's, pictures too (some minutes)
set -euo pipefail
cd "$(dirname "$0")/.."
dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
cd player
cargo rustc -q -p cinder-shape --profile shape --crate-type cdylib
cp "${CARGO_TARGET_DIR:-target}/shape/libcinder_shape.so" "$dir/"
CINDER_SHAPE_SUM="$(python3 ../tools/part_sum.py "$dir/libcinder_shape.so")"
export CINDER_SHAPE_SUM
while read -r f _; do
    case "$f" in ''|'#'*|*.so) continue ;; esac
    for src in "cinder-ui/locales/$f" "cinder-ui/assets/fonts/$f" "cinder-ui/assets/fonts/script/$f" "cinder-ui/assets/$f"; do
        [ -f "$src" ] && break
    done
    cp "$src" "$dir/$f"
done < ../cinder-home/deploy/parts.list
# A dependency that asked for the default features would compile the parts back in, and this run
# would test nothing.
if cargo tree -e features -p cinder-ui -p cinder-app5 --no-default-features -i cinder-ui | grep -qE 'feature "(bundled-parts|shape-linked)"'; then
    echo "test_parts_files: something switches bundled-parts or shape-linked back on" >&2
    exit 1
fi
what=(-p cinder-ui --features "cinder-ui/theme-fonts,cinder-ui/scripts" --lib --test parts_missing)
[ "${1:-}" != all ] || what=(-p cinder-ui -p cinder-app5)
export CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true
CINDER_PARTS_DIR="$dir" cargo test -q --release --no-fail-fast --no-default-features "${what[@]}"
# The theme page with no theme font on the player.
mkdir "$dir/empty"
CINDER_PARTS_DIR="$dir/empty" cargo test -q --release --no-default-features -p cinder-app5 --lib \
    theme_page_says_when_its_font -- --nocapture 2>&1 | tee "$dir/log"
# One log line a file that is not there, however often it is drawn from.
if ! grep -q 'CinderSerif-Regular.ttf not installed' "$dir/log" ||
    [ -n "$(grep 'not installed' "$dir/log" | sort | uniq -d)" ]; then
    echo "test_parts_files: a missing font should be logged once" >&2
    exit 1
fi
