#!/usr/bin/env bash
# render_screenshots.sh — regenerate the README's screenshots from the UI as it is now.
#
#   tools/render_screenshots.sh            render every preview, copy the README's into docs/screenshots
#   tools/render_screenshots.sh --check    render and compare only; exit 1 if any README image is stale
#
# WHY. The README's images are previews cinder-host renders — the same frames golden5.txt hashes —
# copied into docs/screenshots by hand, and by 2026-09-14 several showed a UI two releases old.
# Nothing ever re-copied them, because nothing knew which preview each image was. The map below is
# that knowledge (recovered by matching every image to a preview byte for byte), and
# tools/release.sh runs this before every tag so the README describes the release it ships with.
#
# hero.png (a composed image nothing links to), style-*.png and phone-remote.png (v0.4 screens that
# older pages still name) are left alone. Exit codes: 0 up to date or updated, 1 stale (--check), 2 could not render, or a
# preview in the map no longer exists (renamed in cinder-host: fix the map).
set -uo pipefail
cd "$(dirname "$0")/.." || { echo "cannot reach the repo root" >&2; exit 2; }

CHECK=""
[ "${1:-}" = "--check" ] && CHECK=1

# docs/screenshots/<name>.png  <-  player/out/v5/<preview>.png
MAP=(
    now-playing:cinder-np-big              now-playing-night:cinder-night-np-full-big
    up-next:cinder-up-list-big             up-next-queue:cinder-up-history-big
    up-next-reorder:cinder-up-drag-big     volume:cinder-volume-big
    library-albums:cinder-lib-albums-big   library-songs:cinder-lib-songs-big
    library-artists:cinder-lib-artists-big library-playlists:cinder-lib-playlists-big
    folders:cinder-lib-folders-big         album:cinder-page-album-big
    artist:cinder-page-artist-big          track-info:cinder-page-info-big
    equalizer:cinder-eq-big                sound:cinder-sound-big
    bluetooth:cinder-bluetooth-big         sound-quality:cinder-bt-quality-big
    usb-dac:cinder-usbdac-big              fm-radio:cinder-fm-big
    settings:cinder-settings-big           look:cinder-look-big
    themes:cinder-themes-big               palette:cinder-colours-big
    shelf:cinder-shelf-big                 lock:cinder-lock-big
    places:cinder-np-places                pull-down:cinder-quick-big
    moods:cinder-moods-tiles-big           welcome:cinder-welcome-big
    visualiser-bars:cinder-viz-np-big      visualiser-ribbon:cinder-viz-over-big
    now-playing-lyrics:cinder-lyrics-big   wifi-options:cinder-wifi-options-big
    internet-radio:cinder-netradio-big     speakers:cinder-speakers-big
    delete-music:cinder-page-info-delete-armed-big
)

# A clean render, with the real-cover overrides unset: those read files outside the tree, and the
# README must show what anyone gets from this commit.
rm -rf player/out
if ! ( cd player && env -u CINDER_PREVIEW_T48 -u CINDER_PREVIEW_T96 \
        cargo run --release -q -p cinder-host -- --v5 >/dev/null ); then
    echo "cinder-host failed to render the previews" >&2
    exit 2
fi

stale=0; updated=0; missing=0
for pair in "${MAP[@]}"; do
    name="${pair%%:*}"; preview="${pair#*:}"
    src="player/out/v5/$preview.png"; dst="docs/screenshots/$name.png"
    if [ ! -f "$src" ]; then
        printf '  MISSING  %-24s preview %s no longer exists — update the map\n' "$name" "$preview"
        missing=1; continue
    fi
    if [ -f "$dst" ] && cmp -s "$src" "$dst"; then
        printf '  ok       %s\n' "$name"
        continue
    fi
    if [ -n "$CHECK" ]; then
        printf '  STALE    %-24s differs from %s\n' "$name" "$preview"; stale=$((stale+1))
    else
        cp "$src" "$dst"
        printf '  updated  %-24s from %s\n' "$name" "$preview"; updated=$((updated+1))
    fi
done

[ "$missing" = 0 ] || exit 2
if [ -n "$CHECK" ]; then
    [ "$stale" = 0 ] && { echo "README screenshots match the current UI."; exit 0; }
    echo "$stale README screenshot(s) are stale — run tools/render_screenshots.sh"
    exit 1
fi
echo "README screenshots: $updated updated, $(( ${#MAP[@]} - updated )) already current."
