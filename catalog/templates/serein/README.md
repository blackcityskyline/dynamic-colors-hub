# Serein

Serein is a lightweight, 100% native Discord client written in Rust, designed
for fast startup and low overhead without Electron.

## Requirements

- Serein
- jq

```sh
# Debian / Ubuntu
sudo apt install jq

# Fedora
sudo dnf install jq

# Arch Linux
sudo pacman -S jq
```

## Setup

1. Open DCH Settings → Templates.
2. Enable **serein**.
3. In DCH Settings → Theme, enable **Sync color scheme** so Serein's
   **System** appearance follows DCH's Light/Dark mode.
4. In Serein, select the **DCH** theme manually and choose **System** appearance.
5. Restart Serein after DCH renders new palette colors to load the updated
   theme.

The theme package is stored at
`$XDG_DATA_HOME/serein/extensions/themes/dch/package.json`. When
`XDG_DATA_HOME` is unset, it is stored at
`~/.local/share/serein/extensions/themes/dch/package.json`.

The `reload.sh` hook writes the rendered theme package to this `package.json` file.
