#!/usr/bin/env bash
# MacTahoe folder icons — dynamic color template for DCH.
# Reads colors-final, finds the closest MacTahoe palette color to the
# target, then recolors the base theme's folder SVGs.
set -euo pipefail

CONFIG_DIR="$(cd "$(dirname "$0")" && pwd)"
COLOR_FILE="$CONFIG_DIR/colors-final"

[[ -f "$COLOR_FILE" ]] || exit 0

mapfile -t lines <"$COLOR_FILE"

TARGET="${lines[0]//[# ]/}"
[[ ${#TARGET} -ge 6 ]] || exit 0
TARGET="${TARGET:0:6}"

TR=$((16#${TARGET:0:2}))
TG=$((16#${TARGET:2:2}))
TB=$((16#${TARGET:4:2}))

MAPPING="${lines[${#lines[@]}-1]}"

closest=$(
  awk -v r="$TR" -v g="$TG" -v b="$TB" -v m="$MAPPING" '
  function rgb2hsv(r,g,b, mx,mn,d,h,s,v,t) {
    r/=255; g/=255; b/=255
    mx = (r>g)?(r>b?r:b):(g>b?g:b)
    mn = (r<g)?(r<b?r:b):(g<b?g:b)
    v = mx
    d = mx - mn
    if (d == 0) { s = 0; h = 0 }
    else {
      s = d / mx
      if (mx == r) {
        t = (g - b) / d
        if (t < 0) t += 6
        h = 60 * t
      } else if (mx == g) {
        h = 60 * (((b - r) / d) + 2)
      } else {
        h = 60 * (((r - g) / d) + 4)
      }
    }
    return h SUBSEP s SUBSEP v
  }
  BEGIN {
    WH = 10; WS = 1; WV = 0.3
    split(rgb2hsv(r,g,b), tgt, SUBSEP)
    th = tgt[1]; ts = tgt[2]; tv = tgt[3]
    n = split(m, arr)
    for (i = 1; i <= n; i++) {
      split(arr[i], p, ":")
      cr = strtonum("0x" substr(p[2],1,2))
      cg = strtonum("0x" substr(p[2],3,2))
      cb = strtonum("0x" substr(p[2],5,2))
      split(rgb2hsv(cr,cg,cb), c, SUBSEP)
      ch = c[1]; cs = c[2]; cv = c[3]
      dh = th - ch
      if (dh < 0) dh = -dh
      if (dh > 180) dh = 360 - dh
      dh /= 180
      ds = ts - cs
      dv = tv - cv
      d = WH * (ts*cs) * dh*dh + WS * ds*ds + WV * dv*dv
      if (min == "" || d < min) { min = d; name = p[1] }
    }
    print name
  }
')

msg() { printf '%s: %s\n' "${0##*/}" "$*"; } >&2

# Palette hex values
declare -A PALETTE=(
  [blue]=006efd   [green]=27d83d  [grey]=686868
  [orange]=ff8b1d [purple]=aa5adc [red]=fe342c   [yellow]=ffc61d
  [nord]=5a6885
)

# Compute HSV variants (dark / main / medium / light) for a hex color.
color_variants() {
  local hex="$1"
  local r g b
  r=$((16#${hex:0:2}))
  g=$((16#${hex:2:2}))
  b=$((16#${hex:4:2}))
  awk -v r=$r -v g=$g -v b=$b '
function rgb2hsv(r,g,b,  mx,mn,d,h,s,v,t) {
  r/=255; g/=255; b/=255
  mx=(r>g)?(r>b?r:b):(g>b?g:b); mn=(r<g)?(r<b?r:b):(g<b?g:b)
  v=mx; d=mx-mn
  if(d==0){s=0;h=0} else { s=d/mx
    if(mx==r){t=(g-b)/d;if(t<0)t+=6;h=60*t}
    else if(mx==g){h=60*(((b-r)/d)+2)}
    else{h=60*(((r-g)/d)+4)}
  }
  return h SUBSEP s SUBSEP v
}
function hsv2rgb(h,s,v,  hi,f,p,q,tm,rv,gv,bv) {
  hi=int(h/60)%6; f=h/60-int(h/60)
  p=v*(1-s); q=v*(1-f*s); tm=v*(1-(1-f)*s)
  if(hi==0){rv=v;gv=tm;bv=p}
  else if(hi==1){rv=q;gv=v;bv=p}
  else if(hi==2){rv=p;gv=v;bv=tm}
  else if(hi==3){rv=p;gv=q;bv=v}
  else if(hi==4){rv=tm;gv=p;bv=v}
  else{rv=v;gv=p;bv=q}
  printf "%02x%02x%02x", int(rv*255), int(gv*255), int(bv*255)
}
BEGIN {
  split(rgb2hsv(r,g,b), t, SUBSEP)
  h=t[1]+0; s=t[2]+0; v=t[3]+0
  ds=s*1.25; if(ds>1)ds=1; dv=v*0.80
  hsv2rgb(h,ds,dv); printf "\n"
  printf "%02x%02x%02x\n",r,g,b
  ms=s*0.90; mv=v*1.10; if(mv>1)mv=1
  hsv2rgb(h,ms,mv); printf "\n"
  ls=s*0.75; lv=v*1.15; if(lv>1)lv=1
  hsv2rgb(h,ls,lv); printf "\n"
}'
}

# All known blue shades used in MacTahoe SVGs (main + gradient)
BLUE_SHADES=(006efd 56a1d3 67b1de 7cc1ea 88ccf2 46a2d7 008ea2 60c0f0 83d4fb)

active_theme() {
  local t
  t="$(gsettings get org.gnome.desktop.interface icon-theme 2>/dev/null || true)"
  t="${t//\'/}"
  [[ -n "$t" ]] && printf '%s' "$t"
}

# macos_icons picks the variant, but matugen may run the two post_hooks in
# either order. Recompute the same choice from the target so this script always
# recolors the theme that will be active, not whatever was active a moment ago.
variant_for() {
  HEX="$1" python3 - <<'PY'
import colorsys, os, sys

h = os.environ["HEX"]
r, g, b = (int(h[i:i+2], 16) / 255 for i in (0, 2, 4))
hue, sat, val = colorsys.rgb_to_hsv(r, g, b)
hue *= 360
if sat < 0.05 or val < 0.12:
    print("grey")
    sys.exit()
variants = {"blue": 217, "green": 116, "red": 5, "yellow": 47,
            "orange": 29, "purple": 280, "nord": 220}
print(min(variants, key=lambda k: min(abs(hue - variants[k]), 360 - abs(hue - variants[k]))))
PY
}

find_system_source() {
  local name="$1" base
  for base in /usr/share/icons /usr/local/share/icons; do
    if [[ -f "$base/$name/index.theme" && ! -f "$base/$name/.tahoe-overlay" ]]; then
      printf '%s' "$base/$name"
      return 0
    fi
  done
  return 1
}

# ── main ──────────────────────────────────────────────────────────────────────

theme_name="$(active_theme)" || {
  msg "Cannot detect active icon theme"
  exit 1
}

# Recolor the variant the palette will select, even if macos_icons has not run
# yet. Same hue mapping as that template, so both land on one theme.
if [[ "$theme_name" == MacTahoe-* ]]; then
  expected_variant="$(variant_for "$TARGET")"
  theme_mode="${theme_name##*-}"
  [[ "$theme_mode" == "light" ]] || theme_mode="dark"
  expected="MacTahoe-${expected_variant}-${theme_mode}"
  if [[ -d "/usr/share/icons/$expected" || -d "$HOME/.local/share/icons/$expected" ]]; then
    theme_name="$expected"
  fi
fi

sys="$(find_system_source "$theme_name")" || {
  msg "System source for '$theme_name' not found"
  exit 1
}

usr="$HOME/.local/share/icons/$theme_name"

# First run: symlink everything from system, then replace places with real copies
if [[ ! -f "$usr/index.theme" ]]; then
  mkdir -p "$usr"
  for d in "$sys"/*/; do
    dname="${d%/}"
    dname="${dname##*/}"
    ln -sfn "$d" "$usr/$dname"
  done
  for f in "$sys"/*.*; do
    fname="${f##*/}"
    [[ "$fname" == "icon-theme.cache" || "$fname" == "AUTHORS" || "$fname" == "COPYING" ]] && continue
    ln -sfn "$f" "$usr/$fname"
  done
  # Replace symlinked places with real copies for recoloring
  rm -f "$usr/places" "$usr/places@2x"
  cp -rf --no-dereference "$sys/places" "$usr/" 2>/dev/null || true
  [[ -d "$sys/places@2x" ]] && cp -rf --no-dereference "$sys/places@2x" "$usr/" 2>/dev/null || true
fi

# Save pristine originals on first run, restore before each recolor
orig="$usr/.tahoe-orig"
if [[ ! -d "$orig/places" ]]; then
  mkdir -p "$orig"
  cp -rf --no-dereference "$sys/places" "$orig/" 2>/dev/null || true
  [[ -d "$sys/places@2x" ]] && cp -rf --no-dereference "$sys/places@2x" "$orig/" 2>/dev/null || true
fi
# Recoloring reads the pristine copies under "$orig" and writes straight into
# "$usr", so a repeat paint with the same palette rewrites nothing.

# The active theme name is the honest source: MacTahoe-green-dark uses
# #27d83d, MacTahoe-nord-dark uses #5a6885, and hue-distance against the
# muted palette can pick "grey". Replace the source theme's own shade, not
# the default blue, or a nord theme keeps its blue when the palette moves.
variant_from_theme=""
if [[ "$theme_name" =~ ^MacTahoe-([a-z]+)- ]]; then
  variant_from_theme="${BASH_REMATCH[1]}"
fi
src_variant="${variant_from_theme:-$closest}"
src_hex="${PALETTE[$src_variant]:-${PALETTE[$closest]}}"
[[ -n "$src_hex" ]] || exit 0

tgt_hex="${PALETTE[$closest]}"  # same palette color, but we replace with TARGET
# Actually: we replace src_hex (the palette color closest to target)
# with the target color itself. But the target may not be a palette color.
# So we just replace the palette hex with the target hex directly.

# Compute target color variants for gradient replacement
tgt_variants="$(color_variants "$TARGET")"
tgt_dark="#$(sed -n '1p' <<<"$tgt_variants")"
tgt_main="#${TARGET}"
tgt_med="#$(sed -n '3p' <<<"$tgt_variants")"
tgt_light="#$(sed -n '4p' <<<"$tgt_variants")"

# Source hex -> target hex, one entry per shade the SVGs use.
map_spec=""
add_map() { map_spec+="$1=$2,"; }
# Each blue shade maps to one target variant: dark, main, medium, light.
add_map 008ea2 "$tgt_dark"
add_map 56a1d3 "$tgt_dark"
add_map 006efd "$tgt_main"
add_map 46a2d7 "$tgt_main"
add_map 67b1de "$tgt_main"
add_map 60c0f0 "$tgt_med"
add_map 7cc1ea "$tgt_med"
add_map 83d4fb "$tgt_light"
add_map 88ccf2 "$tgt_light"

# Also replace the source theme's main color when it is not the default blue
if [[ "$src_hex" != "006efd" ]]; then
  src_variants="$(color_variants "$src_hex")"
  add_map "$(sed -n '1p' <<<"$src_variants")" "$tgt_dark"
  add_map "$src_hex" "$tgt_main"
  add_map "$(sed -n '3p' <<<"$src_variants")" "$tgt_med"
  add_map "$(sed -n '4p' <<<"$src_variants")" "$tgt_light"
fi

# Monochrome symbols keep a muted tint of the target instead of their own grey.
mono_hex="$(printf '%02x%02x%02x' $((TR * 38 / 100 + 40)) $((TG * 38 / 100 + 40)) $((TB * 38 / 100 + 40)))"

# One process for the whole tree: the old loop spawned a sed per file (~1400
# of them) and took ten seconds. Files already holding the right color are
# left untouched, so a repeat palette skips the icon cache rebuild too.
changed=$(
  MAP_SPEC="$map_spec" GREY_MAP="dedede=$mono_hex,363636=$mono_hex,51546e=$mono_hex" \
    python3 - "$orig" "$usr" <<'PY'
import os
import re
import sys

orig, usr = sys.argv[1], sys.argv[2]

def parse(spec):
    out = {}
    for pair in spec.strip(",").split(","):
        if "=" not in pair:
            continue
        src, dst = pair.split("=", 1)
        out[src.lower()] = "#" + dst.lstrip("#")
    return out

colors = parse(os.environ["MAP_SPEC"])
greys = parse(os.environ["GREY_MAP"])
hexes = re.compile(r"#([0-9a-fA-F]{6})")

changed = 0
for sub in ("places", "places@2x"):
    root = os.path.join(orig, sub)
    if not os.path.isdir(root):
        continue
    for base, _dirs, files in os.walk(root):
        for name in files:
            if not name.endswith(".svg"):
                continue
            src = os.path.join(base, name)
            if os.path.islink(src):
                continue
            with open(src, "rb") as handle:
                raw = handle.read()
            text = raw.decode("utf-8", "surrogateescape")
            out = hexes.sub(
                lambda m: colors.get(m.group(1).lower(), m.group(0)), text
            )
            # No palette shade here: the old loop skipped the file as well.
            if out == text:
                continue
            out = hexes.sub(
                lambda m: greys.get(m.group(1).lower(), m.group(0)), out
            )
            if out == text:
                continue
            dst = os.path.join(usr, os.path.relpath(src, orig))
            data = out.encode("utf-8", "surrogateescape")
            try:
                with open(dst, "rb") as handle:
                    if handle.read() == data:
                        continue
            except OSError:
                os.makedirs(os.path.dirname(dst), exist_ok=True)
            with open(dst, "wb") as handle:
                handle.write(data)
            changed += 1

print(changed)
PY
)

((changed > 0)) && gtk-update-icon-cache --force --quiet "$usr" 2>/dev/null || true
