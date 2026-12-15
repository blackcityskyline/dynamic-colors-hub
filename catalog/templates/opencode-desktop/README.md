# OpenCode Desktop

Generates an OpenCode Desktop theme (the `desktop-theme.json` format: `palette`
seeds per mode plus pinned `overrides` tokens) from the DCH palette, with
distinct light and dark variants taken from the palette roles.

OpenCode Desktop 2.5.1 reads no theme files from disk. A custom theme enters
through the GUI plugin API, so `apply.py` inlines the rendered theme into a
local GUI plugin at `~/.config/opencode/plugins/dch-desktop/`
(`gui-experimental.cjs`, `ctx.add(Theme, theme)`) and registers that plugin
directory in the global `opencode.json(c)` `plugins` list. The running app
reloads the plugin bundle when it changes.

After the first paint, select **DCH** once in Settings > Appearance > Theme.
The host keys the theme `dch-desktop:dch`; later paints update it in place.
This is separate from the TUI theme (`templates/opencode/`), which the TUI
reads from `~/.config/opencode/themes/`.
