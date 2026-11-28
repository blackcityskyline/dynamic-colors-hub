# velo

Generate a DCH palette for velo, with separate dark and light colors.

Enable **velo** in **DCH Settings → Templates**. The palette is written to `$XDG_CONFIG_HOME/velo/palettes/current-dch-override.json`.

The Bash post-hook creates or updates `$XDG_CONFIG_HOME/velo/config` with:

```text
palette = "current-dch-override"
```

It also sets `darkmode = false` for DCH's light mode and `darkmode = true` otherwise. Existing unindented `palette` and `darkmode` assignments are replaced; missing assignments are appended, while other lines are retained. The hook uses `~/.config` if `XDG_CONFIG_HOME` is unset.

The hook requires `awk`, `mktemp`, `cmp`, `mv`, `cat`, `rm`, and `mkdir`. It avoids rewriting unchanged existing configs and writes through existing symlinks. Back up your configuration first, since the hook makes no backup. No reload or restart command is issued.
