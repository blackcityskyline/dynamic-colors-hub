# Templates

A template is one file the hub renders with the canonical palette, the command
that puts the result where an application reads it, and a switch. It is not a
second palette authority: `dch paint` never extracts a color, and a template
never changes what a claim means.

## Shape

`~/.config/dch/templates.toml`:

```toml
[templates.kitty]
input_path  = "/home/you/.config/dch/templates/kitty/kitty.conf"
output_path = "/home/you/.config/kitty/themes/dch.conf"
post_hook   = "bash '/home/you/.config/dch/templates/kitty/apply.sh'"
enabled     = true
```

- `input_path` is the body matugen renders. `{{colors.<role>.<dark|light|default>.hex}}`,
  `{{mode}}`, `base16.baseNN` and `| set_alpha:` all work.
- `output_path` is a string, or a list when one body writes several files. A list
  becomes one matugen entry per destination; the hook runs once, on the last.
- `post_hook` is how the application starts using the file: an `@import` in a
  profile, a reload, an icon cache. It runs synchronously, in catalog order,
  through `sh -c`, after the whole render has finished. Hooks are assumed to be
  independent - each one configures its own application and reads no other
  hook's output - so the hub runs eight of them at once and reports the ones
  that failed. `{{ mode }}` in the hook is replaced with the palette mode.
- `enabled` defaults to `true` when the field is absent.

## The switch

`enabled` in this file is the only switch. `dch template on <id>` and
`dch template off <id>` are the only writers. A shell's own template list is not
consulted and is emptied instead - two runners over one app config is the bug
this project removes.

Disabling stops future renders. It does not revert the application: the last
artifact stays, the app keeps importing it, and the `post_hook` is not run in
reverse. Removing the import line is a manual step.

## Import

`dch template import FILE...` reads a noctalia-shaped manifest and merges it into
the catalog. Existing ids are replaced, not duplicated.

- A relative `input_path` resolves against the manifest's own directory, so the
  body stays where it is.
- `~`, `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`, `$XDG_STATE_HOME`, `$XDG_CACHE_HOME`
  and `{{ config_dir }}` expand at import time.
- `input_path_dynamic` / `output_path_dynamic` run once and are stored as
  literals. If the script moves, import again.
- `undo_hook`, `post_action`, `hook_async` and `input_path_modes` are reported
  as not carried, never dropped quietly.
- An entry with no input path or no output path is skipped, with the reason. A
  path that names a missing file is imported and flagged.

A manifest without a `[templates]` or `[theme.templates.user]` table declares
nothing. `[catalog.<name>]` is metadata and is not imported.

## Render

`dch paint [<id>...] [--force]`

1. Load the canonical palette (or `--path`), optionally override the mode.
2. Pick the named ids, or every enabled template.
3. Compare `painted.stamp`: palette hash + mode + catalog digest + the ids
   selected. Unchanged means no render, no hook, no output; a targeted
   `dch paint <id>` stamps only that selection, so a later bare `dch paint`
   still renders the rest. `--force` overrides.
4. Write `matugen-palette.json` and a generated `matugen.toml` into
   `$XDG_STATE_HOME/dch/`.
5. Run `matugen -c matugen.toml json matugen-palette.json`, which renders every
   entry.
6. Run each entry's `post_hook`, eight at a time. A failing hook is reported and
   does not fail the paint: one shell's bad day is not the palette's.

matugen is a renderer here. It is handed the palette file; it is never pointed at
a wallpaper. The one exception is `dch-wall`, where no shell participates.

## Adopting an application

1. Silence the application's own theme engine, if it has one, so one palette has
   one producer.
2. Import its template body and hook into the hub:
   `dch template import <manifest>`.
3. Run `dch paint <id>` and check that the output file exists and the application's
   config now references it.
4. Restart or reload the application. Most read the file only at startup.

## When an application is not themed

- **Is the id in the hub's catalog?** `dch template list | grep <id>`. A template
  directory under `~/.config/dch/templates/` is not registered by existing. Only
  `template add` or `template import` puts it in the catalog, and nothing in the
  shell's own config substitutes for that.
- **Does the output file exist?** The application imports an absolute path. If
  the file is missing, the app shows defaults, not an error.
- **Did the hook run?** `dch paint <id> --force` prints hook failures. A missing
  application config is a hard error by design, not a silent skip.
- **Is a stale copy in play?** The rendered file is whatever `output_path`
  names. An old copy from another producer can still be imported by the
  application; the hub only overwrites what its own hook wired.
