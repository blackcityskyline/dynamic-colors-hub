#!/bin/sh
# Functional check of every dch verb against the live palette files, in a sandbox.
# Needs python3 (JSON assertions) and a writable /tmp. Run from the repo root:
# sh tests/functional.sh
set -e

BIN=$(cd "$(dirname "${DCH:-./target/release/dch}")" && pwd)/$(basename "${DCH:-./target/release/dch}")
CAP="$HOME/.config/capsule/palettes/skwd.json"
DMS="$HOME/.cache/dms/dms-colors.json"
S=$(mktemp -d /tmp/dch-functional.XXXXXX)
P=$S/palette.json
trap 'rm -rf "$S"' EXIT

n=0
ok() { n=$((n + 1)); printf 'ok   %02d  %s\n' "$n" "$*"; }
die() { printf 'FAIL %s\n' "$*" >&2; exit 1; }

[ -x "$BIN" ] || die "build first: cargo build --release"
[ -r "$CAP" ] && [ -r "$DMS" ] || die "needs the live capsule and dux palettes"

# publish: the claim
"$BIN" publish capsule "$CAP" --producer skwd --engine skwd-iris --output LVDS-1 --path "$P" >/dev/null
grep -q '"seq": 1' "$P" || die "the first claim is seq 1"
grep -q '"claimed_at": [1-9]' "$P" || die "a claim is timestamped"
first_hash=$(grep -o '"hash": "[^"]*"' "$P")
first_at=$(grep -o '"claimed_at": [0-9]*' "$P" | grep -o '[0-9]*')
"$BIN" publish capsule "$CAP" --producer skwd --engine skwd-iris --path "$P" >/dev/null
grep -q '"seq": 2' "$P" || die "a second claim outranks the first"
[ "$(grep -o '"hash": "[^"]*"' "$P")" = "$first_hash" ] || die "the same colors are the same hash"
second_at=$(grep -o '"claimed_at": [0-9]*' "$P" | grep -o '[0-9]*')
[ "$second_at" -ge "$first_at" ] || die "a claim re-stamps the clock, never rewinds it"
ok "publish claims, increments seq, keeps the hash"

# publish: a broken store is refused, never replaced with seq 1
printf '{not json' >"$S/bad.json"
if "$BIN" publish capsule "$CAP" --producer skwd --engine skwd-iris --path "$S/bad.json" 2>"$S/bad.err"; then
	die "a malformed stored palette must not be overwritten"
fi
[ "$(cat "$S/bad.json")" = '{not json' ] || die "and the file must be left alone"
grep -q 'malformed palette' "$S/bad.err" || die "and named as malformed"
ok "a broken artifact fails loudly instead of restarting the chain"

# publish: a mode-less producer keeps the mode the hub is in
"$BIN" publish capsule "$CAP" --producer skwd --engine skwd-iris --path "$S/light.json" --mode light >/dev/null
cat >"$S/flat.json" <<'EOF'
{ "dark": { "primary": "#aabbcc" }, "light": { "primary": "#112233" } }
EOF
"$BIN" publish noctalia-flat "$S/flat.json" --producer noctalia --engine noctalia-m3 --path "$S/light.json" >/dev/null
grep -q '"mode": "light"' "$S/light.json" || die "a flat noctalia palette keeps the hub's mode"
ok "a mode-less palette does not flip the hub back to dark"

# status: who is the authority
out=$("$BIN" status --path "$P")
echo "$out" | grep -q '^producer    skwd' || die "status names the producer"
echo "$out" | grep -q '^hash        sha256:' || die "status verifies the hash"
cp "$P" "$S/tampered.json"
sed -i -E '0,/"#[0-9a-fA-F]{6}"/s//"#000001"/' "$S/tampered.json"
"$BIN" status --path "$S/tampered.json" | grep -q 'MISMATCH' || die "status catches an edited palette"
ok "status reports authority and integrity, and flags a touched file"

# render: the formats are the live files
"$BIN" render capsule --path "$P" >"$S/capsule.json"
python3 -c "
import json,sys
a=json.load(open('$CAP')); b=json.load(open('$S/capsule.json'))
sys.exit(0 if a==b else 'capsule shape lost')" || die "render capsule reproduces the live file"
"$BIN" publish dux "$DMS" --producer dux --engine dms-matugen --path "$S/dux.json" >/dev/null
"$BIN" render dux --path "$S/dux.json" >"$S/dux-out.json"
python3 -c "
import json,sys
a=json.load(open('$DMS')); b=json.load(open('$S/dux-out.json'))
sys.exit(0 if a==b else 'dux shape lost')" || die "render dux reproduces the live file"
ok "render reproduces both producer formats byte for byte"

# render --role: unknown is refused, never guessed
if "$BIN" render capsule --path "$P" --role no_such_role >"$S/role.json" 2>"$S/role.err"; then
	die "an unknown role must exit non-zero"
fi
[ "$(cat "$S/role.json")" = "{}" ] || die "an unknown role prints {}"
grep -q 'nothing is invented' "$S/role.err" || die "and says why on stderr"
"$BIN" render capsule --path "$P" --role surface | grep -q '"color"' || die "a known role renders"
ok "an unknown role is an error; a known one renders"

# import: prints, writes nothing
before=$(cat "$P")
"$BIN" import capsule "$CAP" --producer skwd --engine skwd-iris >/dev/null
[ "$(cat "$P")" = "$before" ] || die "import must not touch the store"
ok "import is read-only"

# apply: writes, stamps, skips, rewrites
"$BIN" apply capsule --path "$P" --dir "$S/capsule" >/dev/null
[ -f "$S/capsule/dch.json" ] || die "apply wrote the artifact"
[ -f "$S/capsule/applied.stamp" ] || die "apply stamped it"
"$BIN" apply capsule --path "$P" --dir "$S/capsule" | grep -q 'already current' || die "a second apply is a no-op"
[ "$(grep -o '"seq": 2' "$P")" ] || die "apply is an effect, not a claim: seq stayed 2"
rm "$S/capsule/dch.json"
"$BIN" apply capsule --path "$P" --dir "$S/capsule" | grep -q 'wrote' || die "a missing artifact is rewritten"
ok "apply writes, stamps, skips when current, repairs when deleted"

# apply --mode: a re-render, not a re-extraction
hash_before=$(grep -o '"hash": "[^"]*"' "$P")
"$BIN" apply capsule --path "$P" --dir "$S/light" --mode light >/dev/null
[ "$(grep -o '"hash": "[^"]*"' "$P")" = "$hash_before" ] || die "flipping the mode changed no color"
cmp -s "$S/capsule/dch.json" "$S/light/dch.json" && die "the light artifact must differ"
grep -q ' light$' "$S/light/applied.stamp" || die "the stamp carries the mode"
ok "a mode flip re-renders and leaves the hash alone"

# the shells no longer render anything: noctalia's catalog flags are gone
if "$BIN" apply capsule --path "$P" --dir "$S/x" --templates 2>"$S/g.err"; then
	die "--templates is not a verb of apply anymore"
fi
grep -q 'unknown option: --templates' "$S/g.err" ||
	die "and the old flag is refused by name, not for lacking a value"
if "$BIN" apply dux --path "$P" --dir "$S/dux" --reload 2>"$S/r.err"; then
	die "dux has no verified reload verb"
fi
grep -q 'no reload verb' "$S/r.err" || die "it refuses instead of guessing a socket"
[ -f "$S/dux/dch-theme.json" ] || die "but the artifact was written first: a dead socket cannot lose the palette"
ok "apply hands over a palette, and refuses what it has not verified"

# the hub owns the templates: import, switch, paint
mkdir -p "$S/zathura" "$S/cfg/dch" "$S/state/dch"
cp "$P" "$S/state/dch/palette.json"
cp "$HOME/.cache/noctalia/community-templates/zathura/zathurarc" "$S/zathura/" 2>/dev/null ||
	die "needs a cached community template to import"
cat >"$S/zathura/template.toml" <<EOF
[templates.zathura]
input_path = "zathurarc"
output_path = "$S/zathura.out"
EOF
XDG_CONFIG_HOME="$S/cfg" "$BIN" template import "$S/zathura/template.toml" >/dev/null
XDG_CONFIG_HOME="$S/cfg" "$BIN" template | grep -q '^on   zathura' ||
	die "the catalog lists what the hub owns, and its switch"
XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" paint >/dev/null
expected=$(python3 -c "
import json
p = json.load(open('$P'))
h = p['roles']['background']['dark']
print('rgba(%d, %d, %d, 0.8)' % tuple(int(h[i:i+2], 16) for i in (1, 3, 5)))")
grep -qF "set default-bg" "$S/zathura.out" && grep -qF "$expected" "$S/zathura.out" ||
	die "matugen rendered the hub's own template, from the hub's palette"
XDG_CONFIG_HOME="$S/cfg" "$BIN" template off zathura >/dev/null
if XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" paint 2>"$S/off.err"; then
	die "painting with everything off must fail"
fi
grep -q 'no template is enabled' "$S/off.err" || die "and say that is why"
XDG_CONFIG_HOME="$S/cfg" "$BIN" template on zathura >/dev/null
XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" paint | grep -q 'painted' ||
	die "switching it back on repaints"
before=$(cat "$S/zathura.out")
XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" paint | grep -q 'already current' ||
	die "the same palette, mode and catalog paint once"
[ "$(cat "$S/zathura.out")" = "$before" ] || die "and a no-op paints nothing"
ok "the hub stores, switches and applies templates itself; no shell is involved"

# template import: a _dynamic path is run once through the shell and stored
mkdir -p "$S/dyn"
printf 'body' >"$S/dyn/body.tpl"
cat >"$S/dyn/dyn.toml" <<EOF
[templates.dyn]
input_path_dynamic = "echo $S/dyn/body.tpl"
output_path_dynamic = "printf '%s\n%s\n' $S/dyn/one $S/dyn/two"
EOF
XDG_CONFIG_HOME="$S/cfg" "$BIN" template import "$S/dyn/dyn.toml" >/dev/null
XDG_CONFIG_HOME="$S/cfg" "$BIN" template | grep -q "in   $S/dyn/body.tpl" ||
	die "a dynamic input is stored as the literal path it printed"
XDG_CONFIG_HOME="$S/cfg" "$BIN" template | grep -q "out  $S/dyn/one, $S/dyn/two" ||
	die "one printed line is one destination"
cat >"$S/dyn/empty.toml" <<'EOF'
[templates.empty]
input_path_dynamic = "true"
output_path = "out"
EOF
XDG_CONFIG_HOME="$S/cfg" "$BIN" template import "$S/dyn/empty.toml" |
	grep -q 'printed no path' || die "a dynamic path that prints nothing says why"
ok "dynamic paths are resolved once, at import, and kept as literals"

# the hook line: one command, no operands
cat >"$S/cfg/dch/config.json" <<EOF
{ "participants": { "capsule": { "dir": "$S/hook" } } }
EOF
XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" apply --force >/dev/null
[ -f "$S/hook/dch.json" ] || die "bare apply hands the palette to every participant in config.json"
[ -s "$S/zathura.out" ] || die "bare apply paints the enabled templates too"
ok "dch apply alone is the whole hook line"

# apply: an empty catalog is a state, not a failed hook line
mkdir -p "$S/emptycfg/dch" "$S/emptystate/dch"
cp "$P" "$S/emptystate/dch/palette.json"
cat >"$S/emptycfg/dch/config.json" <<EOF
{ "participants": { "capsule": { "dir": "$S/emptyhook" } } }
EOF
XDG_CONFIG_HOME="$S/emptycfg" XDG_STATE_HOME="$S/emptystate" "$BIN" apply --force >/dev/null ||
	die "bare apply must survive a catalog with nothing to paint"
[ -f "$S/emptyhook/dch.json" ] || die "and still hand the palette to the participant"
if XDG_CONFIG_HOME="$S/emptycfg" XDG_STATE_HOME="$S/emptystate" "$BIN" paint 2>"$S/empty.err"; then
	die "paint with no templates is still an error"
fi
grep -q 'is empty' "$S/empty.err" || die "and says the catalog is empty"
XDG_CONFIG_HOME="$S/cfg" "$BIN" template off zathura >/dev/null
XDG_CONFIG_HOME="$S/cfg" XDG_STATE_HOME="$S/state" "$BIN" apply --force >/dev/null ||
	die "bare apply survives every template being switched off"
XDG_CONFIG_HOME="$S/cfg" "$BIN" template on zathura >/dev/null
ok "bare apply tolerates an empty catalog; paint refuses it"

# config: short forms, and refusal to attribute
if [ -r "$HOME/.config/dch/config.json" ]; then
	out=$("$BIN" publish nosuchproducer 2>&1) && die "an unknown producer must fail"
	echo "$out" | grep -q 'has no producer' || die "and list what is configured"
	XDG_CONFIG_HOME="$S/empty" "$BIN" publish capsule "$CAP" --producer skwd --engine skwd-iris --path "$S/nocfg.json" >/dev/null
	[ -f "$S/nocfg.json" ] || die "with no config the long forms still work"
	ok "config drives the short forms; no config changes nothing"
else
	ok "config absent, skipped (short forms need ~/.config/dch/config.json)"
fi

# claim: the hub's own feed is an effect, not a new claim
LIVE=$HOME/.local/state/dch/palette.json
if [ -r "$LIVE" ] && command -v dms >/dev/null 2>&1; then
	wall=$(dms ipc call wallpaper get 2>/dev/null | tr -d '\r\n' || true)
	canon=$(python3 -c "
import json
print(json.load(open('$LIVE'))['source'].get('wallpaper') or '')")
	if [ -n "$wall" ] && [ "$wall" = "$canon" ]; then
		mkdir -p "$S/state/dch"
		cp "$LIVE" "$S/state/dch/palette.json"
		seq_before=$(grep -o '"seq": [0-9]*' "$S/state/dch/palette.json" | head -1)
		out=$(XDG_STATE_HOME="$S/state" "$BIN" claim dux)
		echo "$out" | grep -q 'already the authority' ||
			die "the hub's own wallpaper must be an effect"
		[ "$(grep -o '"seq": [0-9]*' "$S/state/dch/palette.json" | head -1)" = "$seq_before" ] ||
			die "an effect must not bump seq"
		ok "claim treats the hub's own wallpaper as an effect and leaves seq alone"
	else
		ok "claim effect check skipped: dux is not showing the canonical wallpaper"
	fi
else
	ok "claim effect check skipped: no live dux authority"
fi

echo "functional: $n checks passed"
