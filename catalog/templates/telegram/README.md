# Telegram

Generate a Material You theme and chat background for Telegram Desktop from the DCH palette.

Enable **Telegram** in **DCH Settings → Templates**. Every paint writes:

- `$XDG_CONFIG_HOME/telegram-desktop/themes/dch/colors.tdesktop-theme` - the rendered palette (matugen output)
- `$XDG_CONFIG_HOME/telegram-desktop/themes/dch.tdesktop-theme` - the zip Telegram reads: `colors.tdesktop-theme` + `background.png`
- `$XDG_CONFIG_HOME/telegram-desktop/themes/background.png` - the same PNG, for picking by hand in **Chat background**

The background is a vertical wash from `background` to `surface_container_low`, painted per mode, so the chat area follows the palette instead of keeping whatever wallpaper was picked last.

`telegram.tdesktop-theme` defines every one of the 467 keys in Telegram's stock night theme. Telegram applies only the keys a theme sets and keeps the stock blue for the rest, so a partial theme shows blue selected bubbles, blue chat list and stock hover dates next to palette colors. Selection pairs are `secondary_container` / `on_secondary_container`, bubbles are `surface_container_high` in and `primary_container` out, and popups are `inverse_surface` / `inverse_on_surface`.

Apply `dch.tdesktop-theme` once through Telegram's custom-theme controls. Telegram keeps the path of the file it applied, reloads it on startup and watches it while running; after that a repaint is enough, no re-import.

The zip is overwritten in place on purpose: Telegram watches the applied file by inode, and an atomic rename would leave the watcher on the dead file.
