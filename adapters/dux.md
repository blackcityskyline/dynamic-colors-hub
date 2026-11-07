# dux (dms)

QuickShell UI on top of a Go socket server. Plugins and themes come from git
repositories, and color generation is matugen.

## Silence

dux themes its own interface through matugen. Its engine stays **on** because
dux must be able to extract a palette when it is the one that changed the
wallpaper; what turns off is its template runners, so the hub is the only thing
that paints applications. `DMS_DISABLE_MATUGEN=1` is the wrong switch: it is
read at the top of the function that applies a theme, so it stops dux coloring
its own UI as well.

```toml
runDmsMatugenTemplates = false     # dux's own app templates - the ones the hub now owns
runUserMatugenTemplates = false    # the matugen config in ~/.config/matugen
generateThemeAtStartup = false     # no re-extraction on every launch
```

Verified in `~/.config/dms/settings.json`, where `runDmsMatugenTemplates` is
already `false`. The per-app rows on the settings page ("Шаблоны Matugen") sit
under those two switches; `applyGtkColors` and `applyQtColors` run only from
buttons, never on their own.

`quickshell/Common/Theme.qml:2449` — the UI reads `~/.cache/dms/dms-colors.json`.
That file is both dux's producer output and the hub's feed target, which is what
lets one engine serve both directions.

If the shell cycles wallpapers itself (`WallpaperCyclingService`, interval
mode), that cycle is a wallpaper change and therefore a claim. Either keep it as
the authority or turn it off; a cycling consumer would overwrite the hub.

## Feed

dux stays on its **dynamic** theme. It extracts after a wallpaper change, writes
`~/.cache/dms/dms-colors.json`, and DMS watches that file and repaints live.
`dch apply dux` overwrites the same file with `dch render dux` (the canonical
palette in dux's exact shape: `{mode, colors, dank16}`). The external write is
picked up without a restart. Dux therefore consumes the hub's colors during
steady state while still being able to produce for its own claim.

`dch apply dux --dir <somewhere>` writes the same body to
`<somewhere>/dch-theme.json` and stamps it. That copy is what proves the feed
without touching the live cache; the feed itself always writes
`~/.cache/dms/dms-colors.json`, because that is the only file DMS watches.
Dux has no verified reload verb, so `--reload` refuses rather than guessing at a
socket; the external write is the reload.

Do not switch dux back to `custom` to consume: in custom mode it does not
generate a wallpaper palette, so dux can no longer be an authority. That is why
the live theme name is `dynamic` and no `customThemeFile` is set.

## Wallpaper

dux reports its wallpaper to the greeter and lockscreen, so colors alone are not
enough: a stale path there paints the wrong image around the new palette. The
claim records it as `source.wallpaper`, and `dch apply dux` hands it over on
every run.

```sh
dms ipc call wallpaper get                 # current path, used for comparison
dms ipc call wallpaper set <source.wallpaper>
```

`wallpaper set` calls `SessionData.setWallpaper`, writes
`~/.local/state/dms/session.json`, and starts a generation pass. The apply waits
for `dms-colors.json` to be rewritten after that pass, then feeds the canonical
body, retrying for two seconds: a worker that started before the feed can land
after it. If dux is not reachable the apply still writes the artifact and prints
`wallpaper  skipped`; the palette handover never fails on a dead socket.

DankHooks' `onWallpaperPathChanged` fires for the hub's own `wallpaper set` too.
`dch claim dux` ignores a path equal to the canonical `source.wallpaper`, so
that event is an effect, not a new claim.

Per-monitor mode is left alone: `wallpaper set` refuses when
`perMonitorWallpaper` is on, and the claim's `source.output` is a compositor
output name, not a Quickshell screen name.

## Hooks

The DankHooks plugin (github.com/duxlabs-dev/dux-plugins) is the transport.
Configure it in `~/.config/dms/plugin_settings.json`. DankHooks runs the
configured path as `exec PATH event value`, and `dch` accepts the event name as
its first argument, so both fields are the binary itself - no wrapper script:

```json
{ "dankHooks": {
    "enabled": true,
    "wallpaperPath": "/home/black/bin/dch",
    "dankHooksStarted": "/home/black/bin/dch" } }
```

| hook | value | hub treats it as |
| --- | --- | --- |
| `onDankHooksStarted` | `started` or `restarted` | pull: apply dux, run by `dch` itself |
| `onWallpaperChanged` | wallpaper path | claim, or effect if it is the hub's own path |
| `onMonitorWallpapersChanged` | JSON map of output to path | claim per changed path |
| `onThemeChanged` | theme name | effect |
| `onMatugenCompleted` | `mode:success\|no-changes\|error` | effect, never a claim |
| `onLightModeChanged` | `light` or `dark` | mode flip, no re-extraction |

`onMatugenCompleted` is the loop waiting to happen: dux finishes generating,
the hub applies, dux generates again. Nothing is wired to it.

A hook must return fast. When `dch` is invoked through a DankHooks event it
writes its report and the template hooks' chatter to
`~/.local/state/dch/claim.log`, so a successful apply does not turn template
warnings into on-screen toasts. A non-zero exit is still a
`ToastService.showError`, so a genuinely broken adapter stays visible.

`onDankHooksStarted` is the only startup event dux emits for its persisted
wallpaper; `onWallpaperChanged` does not fire on boot, which makes the start
hook safe to treat as a pure consume.

## Read (when dux is the producer)

`~/.cache/dms/dms-colors.json` is what dux writes after running matugen:
`{mode, colors: {dark: {role: hex}, light: {role: hex}}, dank16: {color0..15:
{dark, light, default}}}`. `dch import dux` reads it.

`~/.cache/dms/matugen-seeds.json` keys entries as
`<wallpaper path>|<scheme>|<matugen version>` with the seed hex inside, which is
the provenance the claim needs.
