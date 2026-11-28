# dynamic-colors-hub

One color palette for a desktop that has several shells wanting to own it.

noctalia, dux, capsule and skwd-wall each extract colors from the wallpaper and
then each re-theme the same applications. Two of them running means two
authorities and an argument that shows up as flicker. This project does not
extract colors for a shell. It records whichever participant changed the
wallpaper last, keeps that palette as the one artifact, and hands it to everyone
else in the format they already read.

For a desktop with no shell at all, `dch-wall` is the standalone path: it sets
the wallpaper through a standard backend (hyprpaper, awww, swww, swaybg, wbg,
feh), extracts once with matugen, publishes that as producer `matugen`, and
feeds every participant. When a shell starts it pulls the same canonical
palette and wallpaper through its start hook.

The re-theming is the hub's too. Templates and their apply scripts live in the
hub's catalog: matugen renders them as a pure renderer, then the hub runs
their apply scripts itself, several at a time.
A shell keeps its own interface - panel, OSD, greeter - and paints nothing else.

- `docs/palette-contract.md` - the schema and the rules. Start here.
- `docs/templates.md` - the template catalog: import, switch, render, hook.
- `catalog/` - a snapshot of the templates and apply scripts installed on this
  machine. `sh catalog/install.sh` copies them into `~/.config/dch`.
- `adapters/` - what each participant needs switched off and what it needs fed.
- `AGENTS.md` - how to work on this repo.

## Status

The contract, the palette store, the conversion layer, the template catalog and
all four verbs are implemented and verified against the live palette files and
the live matugen on this machine. There is still no daemon: `dch` is a command a
hook calls, and `adapters/` says which hook to install in each participant.

## Commands

```
dch status                      authority, integrity, how many templates are on
dch publish skwd                claim what that producer just extracted
dch apply                       hand the palette to every shell, then paint
dch paint                       render the enabled templates and run their scripts
dch template                    list templates and their switches
dch template off gtk4           the switch
dch template on gtk4

dch-wall ~/Pictures/wall.jpg    no shell: backend + matugen + publish + apply
dch-wall --restore              reapply the canonical wallpaper on login
```

The short forms read `~/.config/dch/config.json`, which says where each producer
writes its palette and where each shell reads it. Flags win over the file, and
without the file only the long forms work:

```json
{
  "producers": {
    "skwd": { "format": "capsule", "engine": "skwd-iris",
              "file": "~/.cache/skwd-wall-v2/scheme.json" },
    "dux":  { "format": "dux", "engine": "dms-matugen",
              "file": "~/.cache/dms/dms-colors.json" }
  },
  "participants": {
    "noctalia": { "dir": "~/.config/noctalia/palettes", "reload": true },
    "capsule": { "dir": "~/.config/capsule/palettes" },
    "dux": {}
  }
}
```

`render` and `import` are lossless against the two producer formats in use here:
exporting a palette imported from a noctalia or dux file reproduces that file.

`apply` writes the participant's artifact and stamps the hash, so the next call
does nothing. Bare `apply` covers every participant and then paints; that single
word is the whole hook line.

`dch paint` renders every enabled template with `matugen json` over the hub's
palette, and matugen runs each template's `post_hook`. It skips the work when the
palette hash, the mode, the catalog and the selected templates are unchanged -
`--force` to redo anyway.

Templates live in `~/.config/dch/templates.toml`, in the same three fields
noctalia and dux already use:

```toml
[templates.fish]
input_path = "~/dev/me/noctalia-user-templates/user-templates/fish-colors.fish"
output_path = "~/.config/fish/colors.fish"
enabled = true

[templates.qt]
input_path = "~/dev/me/noctalia-user-templates/user-templates/qt.tpl"
output_path = ["~/.config/qt5ct/colors/dch.conf", "~/.config/qt6ct/colors/dch.conf"]
post_hook = "gtk-update-icon-cache -q ~/.local/share/icons/hicolor"
```

`dch template import FILE...` reads noctalia-shaped catalogs in - built-in,
community and settings fragments all speak the same three fields. It resolves
relative paths, `~`, `$XDG_*`, `{{ config_dir }}` and the `_dynamic` path
scripts, and reports the fields only noctalia's runner understands instead of
dropping them quietly. Their templates render unedited: matugen reads
`{{colors.primary.default.hex}}` and `| set_alpha: 0.8` the same way.

## Build

```
cargo build --release
cargo test                     # 35 checks over the contract, formats and catalog
sh tests/functional.sh         # 12 checks over the commands, against the live files
python3 tests/live.py          # six authority/consumer cases on the live desktop
python3 tests/wallpaper.py     # no shell: plain backend, matugen, no hooks
```

The functional tier reads the real palettes on this machine and paints one
imported catalog through the real matugen into a temp dir, so it catches what a
unit test cannot: that a format matches the file a shell actually writes, and
that the generated matugen config is one matugen accepts.

The live tier goes one step further and drives the real skwd, dux and noctalia.
It stops noctalia for the skwd/dux pair, starts it for the pairs that need it,
waits for the palette and every consumer wallpaper to settle, then restores the
original wallpaper and noctalia state. Reports land in
`target/live-tests/<timestamp>/`: `summary.json`, `summary.md`, one directory
per case with its `report.json` and screenshots. It exits non-zero on a failed
check.

The no-shell tier runs the same pattern without any shell: it stops dms, skwd
and noctalia, starts a plain backend (`awww`, `swww` or `swaybg` - auto-detected),
then calls `dch-wall` directly. There is no system hook there, so `dch-wall`
runs `dch apply` itself, which is the same call a shell hook makes. It checks
that matugen claimed the palette, that the producer file matches the canonical
one, that the template outputs and their scripts ran, and that a second run of
the same image is an echo with no repaint. Reports go to the same
`target/live-tests/<timestamp>/` tree. `--backend swaybg` picks the fallback.
