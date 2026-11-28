# Palette contract

The only interface between the hub and every participant. If something is not here, it is not a reason to change colors.

## The canonical artifact

`$XDG_STATE_HOME/dch/palette.json` (falling back to `~/.local/state/dch/palette.json`).

```json
{
  "version": 1,
  "seq": 41,
  "hash": "sha256:...",
  "mode": "dark",
  "source": {
    "producer": "skwd",
    "engine": "skwd-iris",
    "wallpaper": "/home/black/Pictures/wallpapers/cube_prod.webp",
    "output": "LVDS-1",
    "claimed_at": 1793919110
  },
  "roles": {
    "primary": { "dark": "#5b5c7c", "light": "#4a4b6a" },
    "surface": { "dark": "#131315", "light": "#fcf8fb" }
  },
  "base16": {
    "dark":  { "base00": "#0e0e10", "base0F": "#ca9e91" },
    "light": { "base00": "#f2eff3", "base0F": "#4a4458" }
  }
}
```

- `roles` uses Material You role names in `snake_case`. This is the vocabulary the existing noctalia templates already speak, so templates migrate unchanged.
- Every role carries `dark` and `light` in the same file. `mode` picks which one is active. Toggling light/dark is a re-render, never a re-extraction. `base16` is keyed by mode rather than by slot because capsule and dux both theme their terminals per mode; a single flat `base16` would force a re-extraction on every mode flip.
- Each `base16` side is optional. Producers are asked for both, but a noctalia palette file only ever holds the mode it was generated for, and the missing side stays missing.
- `hash` covers `roles` and `base16` only, not `source`, `seq` or `mode`. It is the idempotency key: two producers that agree on colors must produce the same hash, and an unchanged hash means nothing to do.
- `seq` only orders claims. It never authorizes an apply.
- `source` is provenance. It exists so `dch status` can answer "who is the authority right now" without asking any shell.

## Authority

A participant becomes the authority by changing the wallpaper and publishing the palette it extracted from that wallpaper. Nothing else establishes authority.

Specifically, none of these are claims:

- a hook fired because the palette changed
- a startup hook that reads the palette
- a light/dark toggle
- a plugin or theme change that did not move the wallpaper

An adapter that publishes in response to any of those creates a feedback loop: hub applies palette → shell hook fires → shell re-extracts → hub applies again. The rule that only wallpaper changes count is what makes the loop terminate in one step.

### claim: one hook line for both directions

A participant's wallpaper hook calls `dch claim <shell>`. The verb reads the
wallpaper the participant is showing, then decides:

- **same path as `source.wallpaper`** → effect. The hub set that wallpaper while
  feeding this participant; nothing is published and `seq` does not move.
- **skwd startup showing the wallpaper the hub last recorded for it, but not
  the canonical one** → stale restore. The daemon came back after another
  participant moved the wallpaper. Sync this participant to the authority;
  publish nothing.
- **anything else** → claim. Wait for the producer's palette file to be fresh,
  `publish` it (new `seq`, new `claimed_at`), then `apply` every participant and
  paint the templates.

So the same hook is correct in both states: when the participant changed the
wallpaper it claims, and when it is merely replaying what the hub gave it, it is
an effect. `apply` and the participant's own color reload never call `claim`.

The claim is serialized by its own lock, so the authority hook and the fed
participant's hook cannot interleave and publish two different palettes for one
wallpaper change. A hook calls the binary directly where the host allows it:
skwd runs a shell command, and dux passes its event name to the executable, so
`dch onWallpaperChanged <path>` and `dch onDankHooksStarted <state>` are the
same verbs with dux's argument shape.

## Applying to a participant

Each adapter is two halves, and both are required:

1. **Silence.** Turn off the participant's own color engine and its own template runner. Without this, two authorities write the same app config.
2. **Feed.** Hand it the canonical palette in the shape it natively reads, then reload only what it draws for itself.

Where a participant has no palette-file input, the adapter writes a rendered artifact instead and calls that participant's IPC to reload. Rendering a shell's own format is allowed; running its extraction engine is not.

The feed is what `dch apply <shell>` does. A participant's share of the desktop
ends at its own interface: the panel, the OSD, the greeter if it has one.
Application, GTK, Qt and compositor theme files come from the hub's catalog, so
`dch apply` for a shell never renders a template.

## Startup

A cold participant pulls, it does not wait. Each shell's own start hook calls `dch apply <shell>`, which writes that participant's native format from the current canonical palette. This covers the case where the wallpaper changed while the shell was not running. When the participant reports its wallpaper to a greeter or lockscreen, the feed also carries `source.wallpaper` into that participant's own setting; a palette without a claimed wallpaper leaves the participant's wallpaper alone.

A start hook is always an effect, never a claim. dux emits only
`onDankHooksStarted` for its persisted wallpaper, and that hook is
`dch apply dux`. skwd restores through the same post-processing list as a
genuine apply, which is why `claim` distinguishes the two by the wallpaper
path and its own record rather than by the event name.

## Idempotency

`dch apply` compares the last-applied `hash + mode` stamp in the participant's
artifact directory against the canonical palette and skips the render when they
match. It also compares the artifact **content**: a daemon that re-themes itself
(dux after generating, skwd after a restore) writes over the hub's files without
touching the stamp, and content is the only proof the artifact is still the
hub's. Compare on hash and mode, never on `seq`, and never on file mtime: `seq`
orders claims, and a mode flip changes the rendered artifacts without changing a
single color. A participant that reports its wallpaper (dux, skwd) still has the
live value checked against `source.wallpaper`, because that setting is not
covered by the artifact stamp.

The verbs are `claim` (a wallpaper hook: decide effect vs. claim, then publish
and apply), `publish` (a claim: read a participant's file, stamp `seq` and
`claimed_at`, store it atomically) and `apply` (an effect: render, write,
optionally run the participant's own renderer and reload verb).

`~/.config/dch/config.json` carries the per-participant constants - which file a
producer writes, which directory a shell reads, which catalogs `apply` renders -
so a hook is `dch claim skwd` for the wallpaper and `dch apply noctalia` for a
cold start. A shell that fires `wallpaper_changed` on its own persisted
wallpaper at start passes no event path; `claim` reads that as a restore and
applies the authority instead of claiming it. Config never becomes a
second authority: it names paths, a flag on the command line overrides it, and a
producer without an engine is refused instead of defaulted.

## Templates and scripts

The hub stores them, names their outputs, and runs them. Nothing in a shell is
involved, which is the whole reason the division above holds: one runner per app
config, and it is this one.

`~/.config/dch/templates.toml` holds one entry per template, in the three fields
noctalia and dux already use, plus the switch:

```toml
[templates.gtk4]
input_path = "~/dev/me/noctalia-user-templates/user-templates/gtk4.css"
output_path = "~/.config/gtk-4.0/dch.css"
post_hook = "gtk-update-icon-cache -q ~/.local/share/icons/hicolor"
enabled = false
```

`dch paint` renders the enabled entries and stops there. The engine is matugen,
invoked as `matugen json <palette>` over a config the hub generated, with the
palette written in `dch render noctalia` shape - the two schemas are the same
one, so the hub adds no translation of colors and matugen is never pointed at a
wallpaper. Because it is a renderer here, no second color engine exists.

- **The switch is `enabled`, and it is the only one.** A shell's own template lists are not consulted; joining a shell means emptying them.
- **A template's `post_hook` is part of the hub.** It runs at paint time, through `sh -c`, exactly as the shell's own runner used to run it. The hub runs the hooks, not matugen: matugen starts one hook at a time through the login shell, and on this machine that shell costs more than the hook. Hooks configure one application each and read none of each other's output, so the hub runs them together, eight at a time, and reports what fails without failing the paint.
- **Idempotency covers the catalog too.** The stamp is `hash + mode + catalog digest + the ids selected`, so flipping a switch repaints, a targeted `dch paint <id>` does not mark the rest as painted, and an unchanged palette does not. `--force` overrides.
- **`{{ mode }}` inside a hook is substituted by the hub**, because matugen renders template bodies and not hook strings. Inside a body it is matugen's own variable.
- **Portability was measured, not assumed.** Every template on this machine addresses `colors.<role>.default.<format>`, which matugen reads unchanged, `| set_alpha: N` included. Three templates in noctalia's catalogs use `rgb_csv` and `darken`, formats only noctalia has; `rgb_csv` is `rgb | replace: "rgb(", "" | replace: ")", ""`, and `darken` has no equivalent and needs the body rewritten.
- **Import reports what it cannot carry.** `undo_hook`, `post_action` and `hook_async` belong to noctalia's runner and are named in the output rather than dropped in silence; `_dynamic` paths are resolved once and stored literally.

## Formats on this machine

Read off the live files, not from documentation. Two are what producers write
and the hub ingests; two are what consumers read and the hub emits.

### Producer: noctalia / capsule generated palette

`~/.config/capsule/palettes/skwd.json`, 74 roles. `dch import noctalia` reads
it, `dch render noctalia` writes it.

```json
{
  "mode": "dark",
  "is_dark_mode": true,
  "base16": { "base00": "#0e0e10", "base0F": "#ca9e91" },
  "colors": {
    "primary": {
      "dark":    { "color": "#c4c3e9" },
      "light":   { "color": "#1e1f3b" },
      "default": { "color": "#c4c3e9" }
    }
  }
}
```

`default` mirrors whichever mode `mode` selects. noctalia's user templates
address `colors.<role>.default.hex` and `hex_stripped`, `red`, `green`, `blue` -
never `dark` or `light` directly. That is why a mode flip needs no new
extraction: the templates read `default`, and `default` points at the active
mode.

`base16` here carries only the mode the file was generated for. Import fills one
side of the canonical `base16` and leaves the other absent, so exporting an
imported noctalia palette reproduces it exactly, while flipping the mode
afterward leaves the hub with no terminal to render. It reports that instead of
copying the other mode's slots.

### Producer: noctalia's own `theme` output

`noctalia theme <image> --both --scheme <scheme> -o FILE` writes a flat file
with both modes and no `mode` field:

```json
{
  "dark":  { "primary": "#b9c3ff", "terminal_normal_red": "#ff0000" },
  "light": { "primary": "#505b92", "terminal_normal_red": "#aa0000" }
}
```

`dch` treats it as format `noctalia-flat`; the config names the file and the
engine, and the canonical palette keeps the mode the hub is already in. The
terminal roles are also folded back into `base16` slots so a noctalia claim
keeps the 16 ANSI colors every other producer publishes.

### Producer: matugen's own extraction output

`matugen image <image> -m dark -j hex --dry-run` writes `colors` in the same
`colors.<role>.<mode>.color` shape plus a per-mode `base16`:

```json
{
  "mode": "dark",
  "base16": { "base0a": { "dark": { "color": "#ffff00" } } },
  "colors": { "primary": { "dark": { "color": "#b9c3ff" },
                           "light": { "color": "#505b92" } } }
}
```

`dch` reads it as format `matugen`. Slot names are case-folded to the canonical
`base0A`, so `dch paint` can resolve every terminal role. This is the carrier
for `dch-wall`, the shell-less path: matugen is the extractor there and the
result is published with producer `matugen` and engine `matugen-m3`.

### Producer: dux colors file

`~/.cache/dms/dms-colors.json`, 50 roles. `dch import dux` reads it,
`dch render dux` writes it.

```json
{
  "mode": "dark",
  "colors": {
    "dark":  { "primary": "#5b5c7c", "background": "#0c0e12" },
    "light": { "primary": "#4a4b6a", "background": "#f9f9fe" }
  },
  "dank16": {
    "color0": { "dark": "#0c0e12", "light": "#f9f9fe", "default": "#0c0e12" }
  }
}
```

Flat hex per mode, no `{color: ...}` wrapper. `dank16` is `base16` with `colorN`
in place of `baseNN`, and because every slot carries both modes, this format
round-trips completely.

### Consumer: noctalia custom palette file

`~/.config/noctalia/palettes/skwd-wall.json`, and `dch apply noctalia` writes it
as `dch.json`. Mode-keyed, camelCase: 16 `m*` roles plus a terminal block. The
block uses the `terminal_*` roles the palette published and fills the rest from
`base16` through base16-shell's ANSI mapping (`base08` is the red, `base0A` the
yellow, `base00` the black). Matching `base00..base0F` to ANSI 0..15 by index is
wrong - `base01` is a surface, not the shell's red.

The ramp is derived, so an unreadable slot is a rendering bug and not the
producer's intent: a slot under 3:1 against `background` falls back to the
normal colour of the same name (`base01` is a background shade, not a green),
and then to `on_background`. ANSI 0 keeps its colour on purpose. skwd writes a
dark surface into `base07`, which base16-shell hands to bright white, and every
`ESC[97m` then paints dark grey on the terminal's own background.

```json
{
  "dark":  { "mPrimary": "#ffb3ae", "mSurface": "#200e0d" },
  "light": { "mPrimary": "#bb001d", "mSurface": "#fff8f7" }
}
```

### Consumer: noctalia template tokens

`noctalia theme --theme-json FILE`, and what `dch apply noctalia --templates`
renders every catalog from. `dch render noctalia-tokens` writes it. One flat hex
per role, per mode - noctalia derives `hex_stripped`, `rgb_csv` and
`rgba | set_alpha` itself.

```json
{ "dark":  { "surface": "#131315", "primary": "#c4c3e9" },
  "light": { "surface": "#fcf8fb", "primary": "#1e1f3b" } }
```

This map carries every role in the palette and may not carry fewer. A role it
omits makes noctalia fall back to its stock palette without a word, which puts a
color from somebody else's wallpaper into an app the hub is supposed to own.
160 distinct `colors.<role>.<mode>.<format>` references across the built-in,
community and user catalogs all resolve inside the role set above.

### Consumer: dux custom theme file

This is the artifact form, written by `dch render dux-theme` into
`<dir>/dch-theme.json`, not the live feed. Steady-state dux runs its dynamic
theme and the hub overwrites `~/.cache/dms/dms-colors.json` (the producer format
above), which DMS watches and repaints from. That keeps dux able to extract for
its own claims; a custom theme does not.

When a custom theme is used deliberately, `SettingsData.customThemeFile` is read
by `Theme.resolveCustomTheme()`.

The keys are dux's own theme-object names, not matugen role names:
`on_surface` becomes `surfaceText`, `primary_container` becomes
`softPrimaryContainer`, and so on. A raw role name binds to nothing and dux
falls back to its stock palette silently.

```json
{ "dark":  { "primary": "#5b5c7c", "primaryText": "#e8e7ff",
             "surface": "#1e1f22", "surfaceText": "#e6e1e9" },
  "light": { "primary": "#4a4b6a", "primaryText": "#ffffff",
             "surface": "#f9f9fe", "surfaceText": "#1d1b20" } }
```

Point dux at the artifact once; its `FileView` watches the file, so every later
`dch apply` repaints the shell without another call:

```sh
dms ipc call profiles customTheme \
  ~/.local/state/dch/applied/dux/dch-theme.json dch "" "" "" dark
```

## Roles

Two rules hold at the edge of the role set.

**A role the palette does not have is an error, not a fallback.** A hook that
themes one application asks for one role with `--role`. If the palette does not
carry it, `dch` writes `{}` on stdout, names the role on stderr and exits 2. It
never emits a color it was not given: substituting one is how two shells end up
agreeing by accident and disagreeing on the next wallpaper.

**Roles a bare Material generator omits are still required here.** The 13 user
templates reference `terminal_background`, `terminal_foreground`,
`terminal_cursor`, `primary_fixed_dim`, `secondary_fixed_dim`,
`tertiary_fixed_dim`, `surface_container`, `surface_container_low`,
`surface_container_lowest`, `surface_container_high`,
`surface_container_highest`, `scrim`, `shadow`, `inverse_surface`,
`outline_variant`. All of them exist in the palettes generated on this machine,
so the templates migrate unchanged.

`base16` slots are named `base00` through `base0F`, uppercase for the hex
letters, because that is what both producers already write and what dux's
`colorN` indexes into.
