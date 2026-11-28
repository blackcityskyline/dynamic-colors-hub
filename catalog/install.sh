#!/bin/sh
# Install this catalog into ~/.config/dch. Existing templates.toml is backed up.
set -eu
src=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
dst=${XDG_CONFIG_HOME:-$HOME/.config}/dch
mkdir -p "$dst/templates"
if [ -f "$dst/templates.toml" ]; then
    cp -a "$dst/templates.toml" "$dst/templates.toml.bak.$(date +%Y%m%d%H%M%S)"
fi
# Paths are captured from /home/black; retarget them to $HOME.
HOME="$HOME" awk '{gsub("/home/black", ENVIRON["HOME"]); print}' \
    "$src/templates.toml" > "$dst/templates.toml"
cp -a "$src/templates/." "$dst/templates/"
printf 'installed %s templates into %s\n' \
    "$(grep -c '^\[templates\.' "$dst/templates.toml")" "$dst"
