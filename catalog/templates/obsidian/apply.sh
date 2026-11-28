#!/usr/bin/bash
set -euo pipefail

# Discover Obsidian vaults by finding .obsidian directories.
# Creates the snippets/ folder if it doesn't exist and enables the snippet
# in each vault's appearance.json.

snippet_name="dch"

find_vaults() {
    # Vaults live in the usual places; skipping package and cache trees keeps
    # this at ~0.1 s instead of a full 1 s walk on every paint.
    find "$HOME" -maxdepth 4 \
        \( -name node_modules -o -name .cache -o -name .git -o -name target \
        -o -name .venv -o -name venv -o -name .local -o -name snap \
        -o -name .npm -o -name .cargo -o -name .rustup \) -prune \
        -o -name ".obsidian" -type d -print 2>/dev/null || true
}

case "${1:-}" in
    output)
        # Called by dch to determine output paths.
        # Print one path per line for each discovered vault.
        find_vaults | while read -r obsidian_dir; do
            snippets_dir="$obsidian_dir/snippets"
            mkdir -p "$snippets_dir"
            echo "$snippets_dir/$snippet_name.css"
        done
        ;;
    apply)
        # Called after rendering. Enable the snippet in each vault's appearance.json.
        find_vaults | while read -r obsidian_dir; do
            appearance_file="$obsidian_dir/appearance.json"

            if [ ! -f "$appearance_file" ]; then
                printf '{\n  "enabledCssSnippets": ["%s"]\n}\n' "$snippet_name" > "$appearance_file"
                continue
            fi

            # Add dch to enabledCssSnippets if not already present
            python3 -c "
import json, sys

with open('$appearance_file') as f:
    data = json.load(f)

snippets = data.get('enabledCssSnippets', [])
if '$snippet_name' not in snippets:
    snippets.append('$snippet_name')
    data['enabledCssSnippets'] = snippets
    with open('$appearance_file', 'w') as f:
        json.dump(data, f, indent=2)
        f.write('\n')
" 2>/dev/null || true
        done
        ;;
    *)
        echo "Usage: $0 {output|apply}" >&2
        exit 1
        ;;
esac
