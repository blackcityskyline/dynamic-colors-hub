#!/usr/bin/env bash
set -euo pipefail

# Match the previous lookup (XDG_CACHE_HOME with a .config fallback).
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"

if [[ ! -f "$config_dir/snappy-switcher/config.ini" ]]; then
    snappy-install-config
fi

config_file="$config_dir/snappy-switcher/config.ini"
tmp_file="$(mktemp "${config_file}.tmp.XXXXXX")"
sed '/^\[theme\]/,/^\[/ s/^name = .*/name = dch.ini/' "$config_file" >"$tmp_file"
if ! cmp -s "$config_file" "$tmp_file"; then
    cat "$tmp_file" >"$config_file"
fi
rm -f "$tmp_file"

snappy-switcher quit 2>/dev/null || true
snappy-switcher --daemon >/dev/null 2>&1 & disown || true
echo done!
