# Cressida

A native Cressida theme that follows the DCH palette. It covers backgrounds,
text, accents, button hover colors, status colors and code syntax highlighting.
The generated theme follows DCH's active light or dark mode.

## Requirements

Use a current Cressida build with custom TOML themes and the `hover` and
`on_hover` color keys. The theme uses Cressida's standard XDG configuration path.

## Setup

1. Enable **Cressida** in DCH's **Settings > Templates**.
2. In Cressida, open **Settings > Cressida > Themes** and select **DCH**.
3. Under Cressida's **Appearance** settings, choose **System** for desktop mode hints.

DCH creates the theme file and its directory automatically:

```text
$XDG_CONFIG_HOME/cressida/themes/dch.toml
```

When `XDG_CONFIG_HOME` is unset, this is
`~/.config/cressida/themes/dch.toml`.

Cressida watches the theme directory and reloads valid changes while running.
Palette and light/dark changes in DCH apply without restarting Cressida.
Both required Cressida palette sections use DCH's active colors, so they
follow DCH even if the desktop portal reports a different mode. Changing
Cressida's fixed light/dark mode does not select a different set of colors for
this theme. Select another theme if you want Cressida to choose its palette
independently.

Theme selection is per account, so select DCH separately for each account
you use.

No shell hook or manual configuration edit is needed. The template does not
change account preferences. DCH overwrites the generated file on subsequent
theme changes, so save any personal edits under another theme filename.

## Disable

Disable the template in DCH to stop updates. In Cressida, select another
theme. You can then remove `dch.toml` if you no longer need it.
