#!/usr/bin/env bash
# Installs AudioConvert: the app itself and the file manager right-click menu.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"

cargo build --release --manifest-path "$here/Cargo.toml"
install -Dm755 "$here/target/release/audioconvert" "$HOME/.local/bin/audioconvert"

install -Dm644 "$here/icons/audioconvert.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/audioconvert.svg"
install -Dm644 "$here/icons/audioconvert.png" "$HOME/.local/share/icons/hicolor/256x256/apps/audioconvert.png"
install -Dm644 "$here/integration/audioconvert.desktop" "$HOME/.local/share/applications/audioconvert.desktop"

ext_dir="$HOME/.local/share/nautilus-python/extensions"
install -Dm644 "$here/integration/nautilus/audioconvert_menu.py" "$ext_dir/audioconvert_menu.py"

nautilus -q 2>/dev/null || true
echo "Installed. Right-click audio files in Nautilus to see Convert to and Edit ID Tags."
