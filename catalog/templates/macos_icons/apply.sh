#!/usr/bin/env bash
# Pick the MacTahoe folder-colour variant closest to the palette primary and
# switch the GNOME icon theme. The variants are shipped in /usr/share/icons.
set -euo pipefail

COLOR_FILE="$(dirname "$0")/colors-final"
[[ -f "$COLOR_FILE" ]] || exit 0

hex=$(head -n1 "$COLOR_FILE" | tr -d '# ')
[[ ${#hex} -ge 6 ]] || exit 0
hex=${hex:0:6}
mode="${1:-dark}"
[[ "$mode" == "light" ]] || mode=dark

variant=$(HEX="$hex" python3 - <<'PY'
import colorsys, os, sys

h = os.environ["HEX"]
r, g, b = (int(h[i:i+2], 16) / 255 for i in (0, 2, 4))
hue, sat, val = colorsys.rgb_to_hsv(r, g, b)
hue *= 360
if sat < 0.05 or val < 0.12:
    print("grey")
    sys.exit()

variants = {
    "blue": 217, "green": 116, "red": 5, "yellow": 47,
    "orange": 29, "purple": 280, "nord": 220,
}
best = min(variants, key=lambda k: min(abs(hue - variants[k]), 360 - abs(hue - variants[k])))
print(best)
PY
)

theme="MacTahoe-${variant}-${mode}"
if [[ -d "/usr/share/icons/$theme" || -d "$HOME/.local/share/icons/$theme" ]]; then
    gsettings set org.gnome.desktop.interface icon-theme "$theme"

    # gsettings alone only reaches Gnome-aware apps. GTK, Qt, xsettingsd and
    # KDE each keep their own copy under Hyprland.
    cfg="${XDG_CONFIG_HOME:-$HOME/.config}"
    for f in "$cfg/gtk-3.0/settings.ini" "$cfg/gtk-4.0/settings.ini"; do
        [[ -f "$f" ]] || continue
        if grep -q '^gtk-icon-theme-name=' "$f"; then
            sed -i "s|^gtk-icon-theme-name=.*|gtk-icon-theme-name=$theme|" "$f"
        else
            printf 'gtk-icon-theme-name=%s\n' "$theme" >>"$f"
        fi
    done
    for f in "$cfg/qt5ct/qt5ct.conf" "$cfg/qt6ct/qt6ct.conf"; do
        [[ -f "$f" ]] && sed -i "s|^icon_theme=.*|icon_theme=$theme|" "$f"
    done
    [[ -f "$cfg/xsettingsd/xsettingsd.conf" ]] &&
        sed -i "s|^Net/IconThemeName .*|Net/IconThemeName \"$theme\"|" "$cfg/xsettingsd/xsettingsd.conf"
    [[ -f "$cfg/kdeglobals" ]] &&
        sed -i "/^\[Icons\]/,/^\[/ s|^Theme=.*|Theme=$theme|" "$cfg/kdeglobals"
    [[ -f "$cfg/hyprfm/config.toml" ]] &&
        sed -i "s|^icon_theme = .*|icon_theme = '$theme'|" "$cfg/hyprfm/config.toml"
    [[ -f "$cfg/vicinae/settings.json" ]] &&
        sed -i "s|\"icon_theme\": \".*\"|\"icon_theme\": \"$theme\"|" "$cfg/vicinae/settings.json"

    pkill -HUP xsettingsd 2>/dev/null || true
fi
