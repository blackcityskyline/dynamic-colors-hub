# skwd-wall (skwd-wall-v2)

Wallpaper engine. It is the only participant that is a producer by trade and
not a desktop, so it needs the least convincing. It also has a daemon that
restores its state on start, which is the one case a plain wallpaper hook cannot
tell apart from a user change.

## Verified state today

`~/.config/skwd-wall-v2/config.json`:

```json
{
  "theme": {
    "authority": "noctalia",
    "engine": "skwd-iris",
    "targets": [],
    "policy": "wallpaper"
  },
  "features": { "matugen": false },
  "postProcessing": [
    { "command": "/home/black/bin/dch claim skwd", "type": "static" }
  ],
  "postProcessOnRestore": true
}
```

- `policy = "wallpaper"` keeps skwd an authority: a wallpaper change it is asked
  to apply is a claim. `policy = "off"` would make it a consumer only.
- `targets = []` and `features.matugen = false` keep skwd from recoloring
  anything on a wallpaper change; DCH paints the participants.
- The post-processing entry is the whole hook: `dch claim skwd`.

`~/.cache/skwd-wall-v2/outputs.json` maps each output to its current wallpaper:

```json
{ "LVDS-1": { "path": "/home/black/Pictures/wallpapers/cube_prod.webp",
              "type": "static", "mute": true, "volume": 100 } }
```

This machine has one output. The canonical schema still records `output` per
palette so a second monitor does not require a schema change; whether the second
monitor gets its own palette is an adapter decision, not a contract one.

## Engine selection

`theme.engine` picks the extractor (`skwd-iris`, native median-cut, the studio
methods), and `wallpaperProfiles[].settings` can change `theme.engine`,
`theme.mode` and the matugen `colorIndex` / `schemeType` per wallpaper. The hub
does not care which of these produced a palette: it stores the result and the
`source.engine` string that says which it was.

## Silence

- `features.matugen = false` once the hub is applying palettes.
- `theme.targets = []` keeps skwd from recoloring anything on a wallpaper change.
- `postProcessing` holds only the DCH claim hook. The old
  `noctalia-skwd-sync` / `capsule import-skwd` hooks duplicated what the hub does,
  ran before skwd's theme stage, and copied the previous wallpaper's palette.

`theme.authority = "dms"` does **not** import `dms-colors.json`: it runs DMS's
generator against the current wallpaper. skwd only accepts an imported palette
from a look pack or from `theme-origins/`, so the hub feeds skwd directly
instead (see Feed).

## Feed

DCH writes skwd's own artifacts after the palette is final:

- `~/.cache/skwd-wall-v2/scheme.json` - the canonical roles and base16 plus
  `dank16` (`dch render skwd`). skwd writes this file too, so the feed carries no
  role the palette does not have: a read-back must be the same palette, not a
  synthesized one.
- `~/.cache/skwd-wall-v2/skwd-colors.json` and `colors.json` - the flat
  nine-color file skwd's widgets read (`dch render skwd-colors`).

The wallpaper goes through `skwd-helm apply <path> -o <output>` so skwd shows
the claim's image and reports it to anything downstream. The apply triggers
skwd's theme pass; DCH polls `outputs.json` for the new path, waits for
`scheme.json` to be at least as new as `outputs.json`, and then overwrites the
three artifacts. Writing them first would let the pass replace them.

`apply_one` compares artifact **content**, not just the hash stamp, because the
daemon writes over these files on its own passes. A stamp that still matches is
not proof the files are the hub's.

## Claim

A wallpaper change is the only skwd event that claims authority. skwd runs
`postProcessing` after a wallpaper apply and, with `postProcessOnRestore = true`,
also after a daemon restore. skwd executes the entry with `sh -c` detached, so
it is a command, not a script file:

```json
{ "command": "/home/black/bin/dch claim skwd >> \"$HOME/.local/state/dch/claim.log\" 2>&1",
  "type": "static" }
```

`dch claim skwd` reads `outputs.json` for the wallpaper and output (skwd has no
event payload), waits for `scheme.json` to be fresh enough to describe that
wallpaper, then `publish`es it and runs a full `dch apply`. The pre-theme-pass
problem that used to make `capsule import-skwd` one wallpaper behind is solved
by that freshness wait: the hook fires first, the claim waits for the scheme
the theme stage writes afterwards.

Read `~/.cache/skwd-wall-v2/scheme.json`, not
`~/.config/capsule/palettes/skwd.json`.

## Restore vs. change

skwd rewrites `outputs.json` both when it applies a new wallpaper and when it
restores the old one on start, so mtime cannot tell them apart. DCH keeps its
own record of the last wallpaper it saw skwd showing:

```
~/.local/state/dch/applied/skwd/dch-wallpaper
```

The rule in `claim`:

- path equals canonical `source.wallpaper` → effect (the hub fed it back);
  re-apply skwd only, never publish;
- path equals the recorded wallpaper but not the canonical one → stale restore:
  skwd came back showing what it had before, while another participant moved the
  wallpaper. Do **not** claim it; sync skwd to the authority;
- otherwise → genuine claim: publish, apply all, paint templates.

Do not store this record under `~/.cache/skwd-wall-v2/wallpaper`: that path is
already a directory skwd owns.

## Heal

skwd's daemon can finish a theme pass after the claim hook returns, landing on
top of the artifacts the hub just wrote. The sync paths therefore call
`heal_skwd`: apply, wait 1.2 s, apply again. The content check makes the second
pass a no-op unless something was overwritten.

## Open

`outputs.json` is written by skwd; the hub needs a documented way to learn which
output changed rather than re-reading the whole map on every hook.
