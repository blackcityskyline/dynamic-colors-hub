# noctalia

Both roles, at once: the most complete producer on this machine, and the shell
whose 13 user templates and catalogs hold the work. The templates now belong to
the hub; what is left for noctalia is its own interface.

## Verified state today

`~/.local/state/noctalia/settings.toml`:

```toml
[theme]
source = "custom"
custom_palette = "dch"
mode = "dark"
wallpaper_scheme = "m3-content"

[theme.templates]
builtin_ids = []
community_ids = []

[hooks]
colors_changed = "~/bin/noctalia/noctalia-colors-hook"
started = "/home/black/bin/dch apply noctalia"
wallpaper_changed = "/home/black/bin/others/dch-wall -o \"$NOCTALIA_WALLPAPER_CONNECTOR\" \"$NOCTALIA_WALLPAPER_PATH\""
```

`noctalia msg color-scheme-get` prints `<source> <name>`, so the claim is
readable without parsing settings.toml.

## Silence

- `noctalia msg color-scheme-set custom dch` stops it extracting from the
  wallpaper; `source = "custom"` means the palette comes from a file.
- Empty `theme.templates.builtin_ids` and `community_ids`, and drop
  `theme.templates.user.*` entries. Those lists are noctalia's runner: while any
  id sits in one, noctalia re-renders apps the hub has already themed.
  `dch template on/off` is the switch from here on.

## Feed

`~/.config/noctalia/palettes/dch.json` - the shell's own palette, mode-keyed with
camelCase keys, and the only thing noctalia reads:

```json
{
  "dark":  { "mPrimary": "#ffb3ae", "mSurface": "#200e0d", "terminal": { ... } },
  "light": { "mPrimary": "#bb001d", "mSurface": "#fff8f7", "terminal": { ... } }
}
```

16 `m*` roles plus the terminal block. `dch render noctalia-custom` produces it
and `dch apply noctalia` writes it; `noctalia msg color-scheme-set custom dch`
makes it the authority.

The terminal block starts from the `terminal_*` roles and fills the ones the
palette omits from `base16` through base16-shell's ANSI mapping: `base08` is the
red, `base0A` the yellow, `base00` the black, and so on. Measured in
`~/.config/capsule/palettes/skwd.json`, `terminal_normal_red` is `#ffb4ab`, the
same color as `base08`; `base01` is a surface, and reading it as the shell's red
was the old bug. A palette with neither `terminal_*` roles nor `base16` gets no
block, and `dch` reports it.

There is no second artifact for templates. noctalia used to need a flat token
map because its runner took one; matugen takes the generated palette itself.

## Templates

They are the hub's. Import noctalia's three catalogs once, and the work moves
without being rewritten:

```sh
dch template import ~/.config/noctalia/user-templates.toml \
  /usr/share/noctalia/assets/templates/builtin.toml \
  ~/.cache/noctalia/community-templates/yazi/template.toml
dch template          # what is on, what is off
dch paint             # render and run the scripts
```

Import translates, it does not copy: a relative `input_path` resolves against
the manifest's own directory, `{{ config_dir }}` becomes that directory,
`~` and `$XDG_*` expand, an `input_path_dynamic` is resolved by running the
script once and storing the literal, and `undo_hook`, `post_action`,
`hook_async` are reported as not carried rather than dropped quietly. Bodies
stay exactly where they are, so nothing here stops working mid-transition.

Measured on this machine, which is why no template body needed editing: every
one of the 13 user templates and the 9 cached community ones addresses
`colors.<role>.default.<format>`, and matugen reads that path the same way -
`hex`, `hex_stripped`, `rgb`, `rgba`, `red/green/blue`, `base16.baseNN`, `mode`,
and `| set_alpha: 0.8`, which produced zathura's `rgba(19, 19, 21, 0.8)` from the
hub's `surface` under matugen just as it did under noctalia.

Three templates in noctalia's own catalogs use `rgb_csv` and `darken`, formats
only noctalia has. `rgb_csv` is written as
`rgb | replace: "rgb(", "" | replace: ")", ""`; `darken` has no matugen
equivalent and needs its body rewritten. That is the whole port.

- **Never point matugen at a wallpaper.** `dch paint` calls `matugen json`, so
  the palette in the file is the authority and no second extraction engine
  exists.
- **The switch is `enabled` in the hub's catalog.** A template still listed in
  noctalia's settings is not a second authority: it is an app config written
  twice per wallpaper change, and it must be emptied instead.
- **`noctalia msg templates-apply` re-renders from noctalia's own palette**, so
  it is an effect, not a claim, and the hub never calls it.

## Startup and wallpaper changes

`started` fires while noctalia re-shows its persisted wallpaper. It runs
`dch apply noctalia`: the shell pulls the canonical palette and the canonical
wallpaper instead of becoming an authority on boot.

`wallpaper_changed` carries `NOCTALIA_WALLPAPER_PATH` and
`NOCTALIA_WALLPAPER_CONNECTOR`. It runs `dch-wall`, the standalone matugen
path, so a wallpaper picked inside noctalia still ends up as a matugen palette
rather than noctalia's own extraction. The script skips the extraction when the
canonical producer is already `matugen` for that image, so the `apply` that sets
noctalia's wallpaper does not loop.

If noctalia is meant to be the authority instead, `dch claim noctalia` is still
available: it runs `noctalia theme <path> --both --scheme
<theme.wallpaper_scheme> -o <producer file>` and publishes the `noctalia-flat`
result. Do not wire both paths at once.

`dch apply noctalia` writes the shell's own `dch.json`; `noctalia msg
color-scheme-set custom dch` makes that file the palette noctalia repaints
from.
