# OpenCode TUI

Renders the OpenCode TUI theme (`~/.config/opencode/themes/matugen.json`,
selected by `"theme": {"name": "matugen"}` in `cli.json`) in the V2 document
format: a shared `base` token tree plus per-mode `hue` scales and token
overrides. The loader picks V2 by the `base` key; a `theme` key would select
the legacy V1 format instead.

Hue scales are built from palette roles per mode: `neutral` from the
surface-container ramp (step 100 is the ink end in both modes, 900 the paper
end, matching the format's inverted step convention), `blue`/`accent`/
`interactive` from the primary family, `red` from error, `green`/`orange`
from the tertiary family. Mode overrides pin the visible tokens (background,
border, diff, syntax, markdown) to exact roles.

This is the terminal UI theme only. The desktop app uses
`templates/opencode-desktop/`; Kilo's TUI reads its own themes directory.
