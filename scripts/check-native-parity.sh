#!/usr/bin/env bash
# Optional GUI regression for Islas de Bronce, El muelle de las boyas.
# Capture the same starting frame in Studio Play and the exported native
# game at 960x640 (client area only, scale 1, same driver, no movement).
# The only permitted difference is the Stop F5 control at (8,8), 100x31.
# A low colour count rejects matching blank frames or untextured quads.
# This is a smoke check for this fixture, not a generic visual quality test.
# Usage: scripts/check-native-parity.sh play.png game.png [minimum_colours]
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    echo "Usage: $0 PLAY.png GAME.png [minimum_colours]" >&2
    exit 2
fi
minimum=${3-1000}
if [[ ! $minimum =~ ^[1-9][0-9]{0,5}$ ]] || (( minimum > 614400 )); then
    echo "Expected minimum_colours between 1 and 614400" >&2
    exit 2
fi
command -v magick >/dev/null || { echo "ImageMagick 7 required" >&2; exit 2; }
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

prepare() {
    local src=$1 dest=$2 dimensions colours
    [[ -f $src ]] || { echo "Missing file: $src" >&2; exit 2; }
    dimensions=$(magick identify -format '%wx%h' "PNG:$src") || exit 2
    if [[ $dimensions != 960x640 ]]; then
        echo "FAIL $src: expected 960x640, got $dimensions" >&2
        exit 1
    fi
    magick "PNG:$src" +repage -fill black -stroke none -draw 'rectangle 8,8 107,38' "$dest" || exit 2
    colours=$(magick identify -format '%k' "$dest") || exit 2
    printf '%s: %s colours\n' "$src" "$colours"
    if (( colours < minimum )); then
        echo "FAIL $src: fewer than $minimum colours, check textures" >&2
        exit 1
    fi
}

prepare "$1" "$tmp/play.png"
prepare "$2" "$tmp/game.png"
code=0
pixels=$(magick compare -metric AE "$tmp/play.png" "$tmp/game.png" null: 2>&1) || code=$?
if (( code > 1 )); then
    echo "$pixels" >&2
    exit 2
fi
if (( code != 0 )) || [[ $pixels != 0 ]]; then
    echo "FAIL: $pixels different pixels outside Stop F5" >&2
    exit 1
fi
echo "PASS: 0 different pixels outside Stop F5"
