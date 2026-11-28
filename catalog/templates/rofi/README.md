# Rofi

A DCH Rasi theme for Rofi, with rounded panels, highlighted selections, and an eight-line list.

Enable **Rofi** in **DCH Settings → Templates** to generate `$XDG_CONFIG_HOME/rofi/dch.rasi` (normally `~/.config/rofi/dch.rasi`). Then select it explicitly, for example:

```sh
rofi -show drun -theme "${XDG_CONFIG_HOME:-$HOME/.config}/rofi/dch.rasi"
```

Alternatively, reference the generated file from your Rofi configuration. The template has no hook: it does not change your existing configuration or reload a running launcher. Changes are available to subsequent launches using this theme. Keep customizations outside the generated file, which is overwritten on regeneration.
