#!/usr/bin/env bash
# Per-user installer for the Linux KDE Plasma Islet package.
#
# Usage:
#   ./install.sh                 # install to ~/.local
#   PREFIX=/usr/local ./install.sh
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_ROOT="$PREFIX/share/icons/hicolor"
PLASMA_ROOT="$PREFIX/share/plasma/wallpapers"
DOC_DIR="$PREFIX/share/doc/tech.nexora-studios.islet"
APP_ID="tech.nexora-studios.islet"
PLUGIN_ID="org.islet.wallpaper"

if [[ ! -x "$HERE/bin/islet" ]]; then
    echo "error: packaged binary not found at $HERE/bin/islet" >&2
    exit 1
fi

install -Dm755 "$HERE/bin/islet" "$BIN_DIR/islet"

install -Dm644 "$HERE/share/applications/$APP_ID.desktop" "$APP_DIR/$APP_ID.desktop"
# Make the launcher point at the actual installed binary even for custom prefixes.
sed -i "s|^Exec=.*|Exec=\"$BIN_DIR/islet\" --host|" "$APP_DIR/$APP_ID.desktop"

for size in 16 32 48 512; do
    case "$size" in
        16) src="$HERE/share/icons/hicolor/16x16/apps/$APP_ID.png" ;;
        32) src="$HERE/share/icons/hicolor/32x32/apps/$APP_ID.png" ;;
        48) src="$HERE/share/icons/hicolor/48x48/apps/$APP_ID.png" ;;
        512) src="$HERE/share/icons/hicolor/512x512/apps/$APP_ID.png" ;;
    esac
    if [[ -f "$src" ]]; then
        install -Dm644 "$src" "$ICON_ROOT/${size}x${size}/apps/$APP_ID.png"
    fi
done
if [[ -f "$HERE/share/icons/hicolor/scalable/apps/$APP_ID.svg" ]]; then
    install -Dm644 "$HERE/share/icons/hicolor/scalable/apps/$APP_ID.svg" \
        "$ICON_ROOT/scalable/apps/$APP_ID.svg"
fi

if [[ -f "$HERE/LICENSES/Proprietary.txt" ]]; then
    install -Dm644 "$HERE/LICENSES/Proprietary.txt" "$DOC_DIR/copyright"
fi
[[ -f "$HERE/README.md" ]] && install -Dm644 "$HERE/README.md" "$DOC_DIR/README.md"

# Install the Plasma 6 wallpaper package (QML + Qt6 bridge) for this user.
rm -rf "$PLASMA_ROOT/$PLUGIN_ID"
install -d "$PLASMA_ROOT/$PLUGIN_ID"
cp -a "$HERE/share/plasma/wallpapers/$PLUGIN_ID/." "$PLASMA_ROOT/$PLUGIN_ID/"

# Refresh desktop/icon caches when the tools are available; failure is harmless.
command -v update-desktop-database >/dev/null 2>&1 && \
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && \
    gtk-update-icon-cache -q -t -f "$ICON_ROOT" >/dev/null 2>&1 || true
command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental >/dev/null 2>&1 || true

cat <<MSG
Islet installed to $PREFIX

Next steps:
  1. Start the app:  $BIN_DIR/islet --host
     (enable "Launch at sign-in" in settings if you want it after login)
  2. Choose the wallpaper:
     Desktop right-click -> Configure Desktop and Wallpaper -> Wallpaper type: Islet
  3. If Plasma does not list the wallpaper yet, restart plasmashell:
     systemctl --user restart plasma-plasmashell.service

Tray icon: left-click opens settings; right-click menu has "Open Settings..." and "Quit".
MSG
