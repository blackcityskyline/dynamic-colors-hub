#!/usr/bin/env bash
# Telegram reads a theme as a zip: colors.tdesktop-theme plus an optional
# background image. The image is repainted from the same palette, so the chat
# background follows the wallpaper instead of keeping the last one picked by
# hand.
set -euo pipefail

mode="${1:-dark}"
dir="${XDG_CONFIG_HOME:-$HOME/.config}/telegram-desktop/themes"
palette="${XDG_STATE_HOME:-$HOME/.local/state}/dch/palette.json"
colors="$dir/dch/colors.tdesktop-theme"

[ -f "$colors" ] || { echo "telegram: no rendered colors at $colors" >&2; exit 1; }
[ -f "$palette" ] || { echo "telegram: no palette at $palette" >&2; exit 1; }

top=$(jq -r --arg m "$mode" '.roles.background[$m] // empty' "$palette")
bottom=$(jq -r --arg m "$mode" '.roles.surface_container_low[$m] // empty' "$palette")
if [ -z "$top" ] || [ -z "$bottom" ]; then
    echo "telegram: $palette has no background for mode $mode" >&2
    exit 1
fi

mkdir -p "$dir/dch"

# A vertical wash between the palette background and the next surface: a flat
# fill looks like the theme failed to load, a photo fights the bubbles.
python3 - "$top" "$bottom" "$dir/dch/background.png" <<'PY'
import struct, sys, zlib

top, bottom, out = sys.argv[1:4]
width, height = 1600, 1000

def rgb(value):
    value = value.lstrip("#")
    return [int(value[i:i + 2], 16) for i in (0, 2, 4)]

start, end = rgb(top), rgb(bottom)
rows = []
for y in range(height):
    t = y / (height - 1)
    row = bytes(round(a + (b - a) * t) for a, b in zip(start, end)) * width
    rows.append(b"\x00" + row)

def chunk(tag, data):
    return (struct.pack(">I", len(data)) + tag + data
            + struct.pack(">I", zlib.crc32(tag + data)))

png = (b"\x89PNG\r\n\x1a\n"
       + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
       + chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
       + chunk(b"IEND", b""))
with open(out, "wb") as file:
    file.write(png)
PY

python3 - "$dir" <<'PY'
import os, sys, zipfile

dir = sys.argv[1]
final = os.path.join(dir, "dch.tdesktop-theme")
tmp = os.path.join(dir, ".dch.tdesktop-theme.tmp")
with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as archive:
    for name in ("colors.tdesktop-theme", "background.png"):
        archive.write(os.path.join(dir, "dch", name), name)
# Telegram watches the applied theme file itself; a rename would leave the
# watcher on the dead inode, so overwrite in place.
with open(tmp, "rb") as source, open(final, "wb") as target:
    target.write(source.read())
os.remove(tmp)
PY

# The same PNG at the themes root, for picking by hand as a chat background.
cp "$dir/dch/background.png" "$dir/background.png"

# Telegram reloads the exact path it was applied from and keeps the colors
# baked in when that file disappears. A theme applied by an older runner is
# therefore frozen; writing the same bundle to the names those runners used
# revives it on the next start without another "Apply this theme".
for alias in noctalia.tdesktop-theme capsule.tdesktop-theme; do
    cat "$dir/dch.tdesktop-theme" > "$dir/$alias"
done

echo "telegram: packed $dir/dch.tdesktop-theme"
