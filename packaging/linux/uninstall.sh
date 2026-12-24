#!/usr/bin/env bash
# Remove a per-user Islet installation created by install.sh.
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
APP_ID="tech.nexora-studios.islet"
PLUGIN_ID="org.islet.wallpaper"

rm -f "$PREFIX/bin/islet"
rm -f "$PREFIX/share/applications/$APP_ID.desktop"
for size in 16 32 48 512; do
    rm -f "$PREFIX/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
done
rm -f "$PREFIX/share/icons/hicolor/scalable/apps/$APP_ID.svg"
rm -rf "$PREFIX/share/plasma/wallpapers/$PLUGIN_ID"
rm -rf "$PREFIX/share/doc/$APP_ID"

cat <<MSG
Removed Islet from $PREFIX
User settings are kept in ~/.config/islet; remove that directory manually if you also
want to delete saved themes and configuration.
MSG
