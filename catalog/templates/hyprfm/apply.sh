#!/usr/bin/env bash
icon_theme=$(gsettings get org.gnome.desktop.interface icon-theme 2>/dev/null | tr -d "'")
[ -z "$icon_theme" ] && icon_theme='MacTahoe-dark'
sed -i "s/^theme = .*/theme = 'dch'/; s/^dark_theme = .*/dark_theme = 'dch'/; s/^light_theme = .*/light_theme = 'dch'/; s/^icon_theme = .*/icon_theme = '$icon_theme'/" ~/.config/hyprfm/config.toml
