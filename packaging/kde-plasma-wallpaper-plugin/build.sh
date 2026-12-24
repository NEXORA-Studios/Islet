#!/usr/bin/env bash
# Build and install the minimal Qt6 QML bridge plugin used by the Plasma wallpaper package.
# Requires Qt6 development headers, pkg-config, g++ and moc.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$ROOT/build"
QML_OUT_DIR="${1:-$ROOT/contents/ui/islet}"
QT_LIBEXECS="$(qmake6 -query QT_HOST_LIBEXECS 2>/dev/null || true)"
MOC=""
for candidate in "$QT_LIBEXECS/moc" /usr/lib/qt6/moc /usr/lib/qt6/libexec/moc "$(command -v moc6 || true)"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then MOC="$candidate"; break; fi
done
if [ -z "$MOC" ]; then echo "Qt6 moc not found" >&2; exit 1; fi
CXX="${CXX:-g++}"
PKG_CFLAGS="$(pkg-config --cflags Qt6Core Qt6Gui Qt6Quick Qt6Qml)"
PKG_LIBS="$(pkg-config --libs Qt6Core Qt6Gui Qt6Quick Qt6Qml)"

mkdir -p "$BUILD_DIR" "$QML_OUT_DIR"

"$MOC" $PKG_CFLAGS "$ROOT/src/isletbridgeitem.h" -o "$BUILD_DIR/moc_isletbridgeitem.cpp"
"$MOC" $PKG_CFLAGS "$ROOT/src/isletbridgeplugin.h" -o "$BUILD_DIR/moc_isletbridgeplugin.cpp"

"$CXX" -std=c++17 -O2 -fPIC -shared \
    -I"$ROOT/src" \
    $PKG_CFLAGS \
    "$ROOT/src/isletbridgeitem.cpp" \
    "$ROOT/src/isletbridgeplugin.cpp" \
    "$BUILD_DIR/moc_isletbridgeitem.cpp" \
    "$BUILD_DIR/moc_isletbridgeplugin.cpp" \
    $PKG_LIBS \
    -o "$BUILD_DIR/libisletbridgeplugin.so"

cp "$BUILD_DIR/libisletbridgeplugin.so" "$QML_OUT_DIR/libisletbridgeplugin.so"
cat > "$QML_OUT_DIR/qmldir" <<'QMLDIR'
module IsletBridge
plugin isletbridgeplugin
classname IsletBridgePlugin
QMLDIR

echo "Installed QML plugin to $QML_OUT_DIR"
echo "Next: kpackagetool6 --type Plasma/Wallpaper --install \"$ROOT\" (or --upgrade if installed)"
