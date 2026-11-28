# Supersonic

Keeps [Supersonic](https://github.com/supersonic-app/supersonic) aligned with the
active DCH palette. Native and Flatpak installations are supported.

## Setup

1. Launch Supersonic once so its configuration directory exists, then enable
   the Supersonic template in DCH.
2. Open **Settings > Appearance** in Supersonic and select **DCH** from the
   Theme dropdown. Restart Supersonic first if the theme is not listed yet.

Supersonic remembers that selection. Later DCH palette changes rewrite the
theme and use Supersonic's `--reload-theme` IPC command to refresh a running
instance without interrupting playback. If Supersonic is closed, the hook does
nothing and the updated theme is loaded on its next start.

Live reload requires Supersonic 0.21.0 or newer. Older releases can still use
the generated theme but need to be restarted, or switched to another theme and
back, after a palette change.

## Output paths

- Native: `$XDG_CONFIG_HOME/supersonic/themes/dch.toml`
- Flatpak: `~/.var/app/io.github.dweymouth.supersonic/config/supersonic/themes/dch.toml`

The active DCH palette is written into both Supersonic color variants so
the result stays consistent with Supersonic's Dark, Light, and Auto modes.
