#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/256x256/apps"

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 "$SCRIPT_DIR/openrar" "$BIN_DIR/openrar"
install -m 755 "$SCRIPT_DIR/openrar-cli" "$BIN_DIR/openrar-cli"
install -m 644 "$SCRIPT_DIR/openrar.png" "$ICON_DIR/openrar.png"
sed "s|^Exec=.*|Exec=\"$BIN_DIR/openrar\" %F|" "$SCRIPT_DIR/openrar.desktop" > "$APP_DIR/openrar.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" || true
fi

echo "Installed OpenRAR to $BIN_DIR"
echo "Make sure $BIN_DIR is in your PATH."