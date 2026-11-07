# capsule

Already behaves the way the hub wants every participant to behave: it can read a
palette someone else produced. Use it as the reference implementation.

## Verified state today

`~/.config/capsule/config.toml`:

```toml
palette_source = "custom"
custom_palette = "skwd"
```

`~/.config/capsule/palettes/skwd.json` holds the full generated palette, and its
shape is the noctalia generator output: `{mode, is_dark_mode, base16, colors}`
with 74 snake_case roles and each role carrying `dark`, `light` and `default`.
`dch render capsule` reproduces it exactly.

## CLI

```
capsule import-skwd        copy skwd's current scheme into capsule's custom palettes
capsule import-templates   convert noctalia built-in/user/community templates
capsule ping               check if the daemon is running
```

`import-skwd` is the same job the hub does, one producer narrower.
`import-templates` converts noctalia's template catalog. It is not the path the
13 user templates took: they live in the hub's catalog now, and capsule gets the
palette file only.

## Silence

`palette_source = "custom"` plus a `custom_palette` name means capsule stops
generating. There is no separate engine switch to find.

## Feed

Write `~/.config/capsule/palettes/dch.json` with

```
dch apply capsule --dir ~/.config/capsule/palettes
```

which is `dch render capsule` plus a hash stamp so a second call does nothing.
Set `custom_palette = "dch"` and `palette_source = "custom"` once, by hand: that
file is capsule's settings and the hub does not write another shell's settings.

## Liveness

`capsule ping` before applying. Capsule is a daemon, so applying to a dead one
either spawns a stray process or silently does nothing; both are worth avoiding
in a hook that runs on every wallpaper change.

## Open

Whether capsule re-reads its palette file on change or needs a nudge. Check
against a running instance before assuming the write alone is enough.
