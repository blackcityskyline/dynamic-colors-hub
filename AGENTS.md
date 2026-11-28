## What is this?

DCH (dynamic-colors-hub) is a single binary that keeps one global color palette and distributes it to every Wayland shell and app that themes itself from the wallpaper. It replaces per-shell color engines with one authority and one artifact.

The problem it solves: noctalia, dux, capsule and skwd-wall each extract colors from the wallpaper with their own engine and write their own palette. When two run at once they disagree, and each re-themes the apps the other just themed. DCH does not extract colors. It reads the palette the current authority produced, normalizes it, and makes every other participant consume it.

DCH also owns the re-theming itself. Templates live in the hub's catalog: matugen renders them as a pure renderer and dch runs their apply scripts itself, together. A shell repaints its own interface and, if it has one, its greeter: nothing else.

## Repo Structure

- `src/` - Rust. `main.rs` is the `dch` CLI and the ordering of a claim, an apply and a paint. `participants/` holds one module per shell: how to read the wallpaper it is showing, hand it the palette, and ask it to repaint. `palette.rs` holds the canonical palette and every format conversion. `store.rs` owns the on-disk artifact: locking and atomic replace. `config.rs` reads `~/.config/dch/config.json`, which is what makes `dch publish skwd` and `dch apply noctalia` short. `catalog.rs` owns `~/.config/dch/templates.toml`, the hub's own template list, and translates it into the config matugen needs.
- `adapters/` - one file per participant (noctalia, dux, capsule, skwd). Each describes how to silence that shell's own engine and how to hand it the canonical palette.
- `docs/` - `palette-contract.md` is the spec. `templates.md` is the catalog: import, the switch, render, hooks. Everything else follows from the contract.

## Core rules

These are the load-bearing decisions. Violating one reintroduces the bug the project exists to fix.

- **One palette, one writer.** The canonical artifact at `$XDG_STATE_HOME/dch/palette.json` is the only source of truth at any instant. Writes take the lock file and replace via temp + rename; readers must never observe a partial file.
- **Authority is claimed only by a wallpaper change.** A participant that re-renders because the palette changed is applying an effect, not claiming authority. Nothing else counts. This is the loop breaker: adapter runs the palette, palette change fires the adapter hook, adapter would republish - and that republish is ignored because no wallpaper changed.
- **The last wallpaper change wins.** No priority list, no configured master. Any participant can be source and consumer at the same time; whoever moved the wallpaper most recently is the authority until someone else does.
- **Full dual-mode palette, always.** Extract once, store `dark` and `light` together, keep `mode` as the selector. Switching light/dark re-resolves the palette, it does not re-extract it.
- **Idempotent by hash.** Compare the palette hash before applying. Same hash means do nothing, emit nothing, spawn nothing.
- **Consumers read at startup.** A shell that boots cold pulls the current palette through its own start hook; it does not wait for an event that already happened.
- **Never make a shell extract to feed another shell.** Disabling a participant's engine is part of joining it; an adapter that leaves two engines running is wrong even when the colors match.
- **A shell paints its own interface and nothing else.** GTK, Qt, the compositor's theme files and every application come from the hub's catalog. A shell's template runner stays off: two runners over one app config is the bug this project exists to kill, with the palette argument removed.
- **One switch, in the hub.** Whether a template runs is decided by `enabled` in `~/.config/dch/templates.toml` - by `dch template on/off` - and by nothing else. A shell's own template lists are not consulted and are emptied instead.
- **matugen is a renderer for a shell's palette.** dch hands it `matugen json <palette>` with a config it generated. The standalone `dch-wall` path is the one exception: no shell participates there, so matugen extracts the wallpaper and the script publishes the result as format `matugen`. A shell hook never takes that route.

## Rules

- Keep it simple. This is a small CLI plus a JSON contract, not a service that needs supervision.
- Do not edit code in response to a question.
- Never commit, push, or open a PR unless asked.
- Point out glaring issues we missed.
- Guard clauses, early returns.
- The artifact outlives the process that wrote it. Every schema change needs a `version` bump and must stay readable by the older reader or fail loudly; never guess a missing field into a default color.
- Colors are hex strings at the boundary. Do not parse them into channels except where a target format demands it.
- Shell detection is by artifact and env, never by PID hunting.
- `docs/palette-contract.md` and `src/palette.rs` are the same document. Change one, change the other.
- `config.json` never changes what a claim means. It names producers and paths; a flag overrides it, and a producer the config cannot attribute (no engine, no file) is refused rather than defaulted.
- Comment only what the code cannot say: a non-obvious why, a trap, a workaround. One or two lines.
- No library for a simple problem.

## Tests

- A test must fail on the broken code. Otherwise do not write it.
- Format conversion tests use captured real palettes, not hand-written ones. The noctalia, dux and capsule shapes were read off this machine; keep them exact.
- No `cargo test` reads or writes anything under `$HOME`. The store is exercised through a temp dir path passed in.
- No `cargo test` spawns a shell, compositor, or another participant.
- `tests/functional.sh` is the second tier and breaks both rules on purpose: it reads the live palettes, and one check paints an imported catalog through the real `matugen`. It writes nothing outside its temp dir - template output paths are redirected there, and the imported `post_hook`s are not copied. Run it after any change to `apply`, `publish`, `paint`, the catalog or a format.
- `tests/live.py` is the third tier: six authority/consumer cases on this machine's real desktop (skwd, dux, noctalia). It stops and starts noctalia on purpose, moves the real wallpaper, and restores both at the end. Results go to `target/live-tests/<timestamp>/` as `summary.json`, `summary.md` and one report per case; it exits non-zero on a failed check. Run it after a change to `claim`, `apply` or an adapter hook.
- `tests/wallpaper.py` is the no-shell tier: it stops dms, skwd and noctalia, starts a plain backend (`awww`, `swww` or `swaybg`), and calls `dch-wall` itself - the hook line, run by hand. It checks the matugen claim, the producer file, the template outputs and scripts, and that repeating an image is an echo with no repaint. Same report layout. Run it after a change to `publish`, `apply`, `paint`, the catalog or the `dch-wall` path.

## Commit Messages

`area: short lowercase explanation`, for example `store: lock the palette before the temp write`. Description only if required, in simple language.
