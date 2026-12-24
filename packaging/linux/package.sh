#!/usr/bin/env bash
# Build Linux KDE Plasma release artifacts from an already compiled release binary.
#
# Usage:
#   ./packaging/linux/package.sh [version]
#
# Produces in DIST_DIR (default: dist):
#   islet-<version>-linux-<arch>.tar.zst
#   islet-kde-wallpaper-plugin-<version>.tar.zst
#   islet_<version>_<deb-arch>.deb     (when dpkg-deb is available)
#   islet-<version>-1.<rpm-arch>.rpm   (when rpmbuild is available)
#   islet-<version>-1-<arch>.pkg.tar.zst
#   SHA256SUMS
#
# Environment:
#   ISLET_BIN     Path to the islet binary (default: target/release/islet)
#   DIST_DIR      Output directory (default: dist)
#   ARCH          Package architecture (default: host architecture)
#   ZSTD_LEVEL    zstd compression level (default: 19)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VERSION="${1:-}"
if [[ -z "$VERSION" ]]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
fi
VERSION="${VERSION#v}"
if [[ ! "$VERSION" =~ ^[0-9A-Za-z._+-]+$ ]]; then
    echo "error: invalid version '$VERSION'" >&2
    exit 1
fi
ZSTD_LEVEL="${ZSTD_LEVEL:-19}"

case "${ARCH:-$(uname -m)}" in
    x86_64|amd64)  ARCH="x86_64";  DEB_ARCH="amd64"; RPM_ARCH="x86_64" ;;
    aarch64|arm64) ARCH="aarch64"; DEB_ARCH="arm64"; RPM_ARCH="aarch64" ;;
    *)
        echo "error: unsupported architecture '${ARCH:-$(uname -m)}'" >&2
        exit 1
        ;;
esac

BIN="${ISLET_BIN:-$ROOT/target/release/islet}"
if [[ ! -x "$BIN" ]]; then
    echo "error: release binary not found at $BIN (run: cargo build --release -p islet-app)" >&2
    exit 1
fi
if ! command -v zstd >/dev/null 2>&1; then
    echo "error: zstd is required for .tar.zst and Arch Linux packages" >&2
    exit 1
fi

APP_ID="tech.nexora-studios.islet"
PLUGIN_ID="org.islet.wallpaper"
PLUGIN_SRC="$ROOT/packaging/kde-plasma-wallpaper-plugin"
PLUGIN_BUILT="$PLUGIN_SRC/contents/ui/islet/libisletbridgeplugin.so"
if [[ ! -f "$PLUGIN_BUILT" ]]; then
    echo "==> Building KDE Plasma wallpaper plugin"
    "$PLUGIN_SRC/build.sh"
fi

OUT="${DIST_DIR:-$ROOT/dist}"
STAGE_ROOT="$ROOT/target/package"
APP_NAME="islet-${VERSION}-linux-${ARCH}"
APP_STAGE="$STAGE_ROOT/$APP_NAME"
SYS_STAGE="$STAGE_ROOT/root-$APP_NAME"
DEB_STAGE="$STAGE_ROOT/deb-$APP_NAME"
ARCH_STAGE="$STAGE_ROOT/arch-$APP_NAME"
PLUGIN_STAGE="$STAGE_ROOT/$PLUGIN_ID"

rm -rf "$APP_STAGE" "$SYS_STAGE" "$DEB_STAGE" "$ARCH_STAGE" "$PLUGIN_STAGE"
mkdir -p "$OUT" "$APP_STAGE" "$STAGE_ROOT" "$PLUGIN_STAGE"

copy_plugin_payload() {
    local dest="$1"
    mkdir -p "$dest/contents/ui/islet"
    cp "$PLUGIN_SRC/metadata.json" "$dest/metadata.json"
    python3 - "$dest/metadata.json" "$VERSION" <<'PY'
import json, sys
path, version = sys.argv[1], sys.argv[2]
with open(path, encoding="utf-8") as f:
    data = json.load(f)
data.setdefault("KPlugin", {})["Version"] = version
with open(path, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=2)
    f.write("\n")
PY
    cp "$PLUGIN_SRC/contents/ui/main.qml" "$dest/contents/ui/main.qml"
    cp "$PLUGIN_SRC/contents/ui/islet/libisletbridgeplugin.so" "$dest/contents/ui/islet/"
    cp "$PLUGIN_SRC/contents/ui/islet/qmldir" "$dest/contents/ui/islet/"
}

copy_icons() {
    local share_root="$1"
    install -Dm644 "$ROOT/assets/brand/app-icon.png" \
        "$share_root/icons/hicolor/512x512/apps/$APP_ID.png"
    install -Dm644 "$ROOT/assets/brand/tray-48.png" \
        "$share_root/icons/hicolor/48x48/apps/$APP_ID.png"
    install -Dm644 "$ROOT/assets/brand/tray-32.png" \
        "$share_root/icons/hicolor/32x32/apps/$APP_ID.png"
    install -Dm644 "$ROOT/assets/brand/tray-16.png" \
        "$share_root/icons/hicolor/16x16/apps/$APP_ID.png"
    install -Dm644 "$ROOT/assets/brand/islet.svg" \
        "$share_root/icons/hicolor/scalable/apps/$APP_ID.svg"
}

stage_system_root() {
    local root="$1"
    install -Dm755 "$BIN" "$root/usr/bin/islet"
    install -Dm644 "$ROOT/packaging/linux/$APP_ID.desktop" \
        "$root/usr/share/applications/$APP_ID.desktop"
    copy_icons "$root/usr/share"
    copy_plugin_payload "$root/usr/share/plasma/wallpapers/$PLUGIN_ID"
    install -Dm644 "$ROOT/LICENSE" "$root/usr/share/doc/$APP_ID/copyright"
    install -Dm644 "$ROOT/README.md" "$root/usr/share/doc/$APP_ID/README.md"
    install -Dm644 "$ROOT/docs/theme-packages.md" "$root/usr/share/doc/$APP_ID/theme-packages.md"
    mkdir -p "$root/usr/share/doc/$APP_ID/theme-template"
    cp "$ROOT/assets/theme-template/theme.json" "$root/usr/share/doc/$APP_ID/theme-template/"
    cp "$ROOT/assets/theme-template/shader.wgsl" "$root/usr/share/doc/$APP_ID/theme-template/"
}

# ---------- portable tarball ----------
echo "==> Staging portable package $APP_NAME"
install -Dm755 "$BIN" "$APP_STAGE/bin/islet"
install -Dm644 "$ROOT/packaging/linux/$APP_ID.desktop" \
    "$APP_STAGE/share/applications/$APP_ID.desktop"
copy_icons "$APP_STAGE/share"
install -Dm644 "$ROOT/LICENSE" "$APP_STAGE/LICENSES/Proprietary.txt"
install -Dm644 "$ROOT/README.md" "$APP_STAGE/README.md"
install -Dm644 "$ROOT/docs/theme-packages.md" "$APP_STAGE/theme-packages.md"
install -Dm644 "$ROOT/assets/theme-template/theme.json" "$APP_STAGE/theme-template/theme.json"
install -Dm644 "$ROOT/assets/theme-template/shader.wgsl" "$APP_STAGE/theme-template/shader.wgsl"
install -Dm755 "$ROOT/packaging/linux/install.sh" "$APP_STAGE/install.sh"
install -Dm755 "$ROOT/packaging/linux/uninstall.sh" "$APP_STAGE/uninstall.sh"
copy_plugin_payload "$APP_STAGE/share/plasma/wallpapers/$PLUGIN_ID"

tar -C "$STAGE_ROOT" --owner=0 --group=0 --numeric-owner \
    -cf - "$APP_NAME" | zstd -"$ZSTD_LEVEL" -T0 -q -f -o "$OUT/$APP_NAME.tar.zst"
echo "    $OUT/$APP_NAME.tar.zst"

# ---------- standalone KPackage tarball ----------
echo "==> Staging KDE Plasma wallpaper package $PLUGIN_ID"
copy_plugin_payload "$PLUGIN_STAGE"
tar -C "$STAGE_ROOT" --owner=0 --group=0 --numeric-owner \
    -cf - "$PLUGIN_ID" | zstd -"$ZSTD_LEVEL" -T0 -q -f \
    -o "$OUT/islet-kde-wallpaper-plugin-${VERSION}.tar.zst"
echo "    $OUT/islet-kde-wallpaper-plugin-${VERSION}.tar.zst"

# ---------- shared system install tree (used by deb/rpm/Arch packages) ----------
stage_system_root "$SYS_STAGE"

# ---------- Debian / Ubuntu package ----------
if command -v dpkg-deb >/dev/null 2>&1; then
    echo "==> Staging Debian package for $DEB_ARCH"
    mkdir -p "$DEB_STAGE"
    cp -a "$SYS_STAGE/." "$DEB_STAGE/"
    INSTALLED_SIZE="$(du -sk "$SYS_STAGE/usr" | cut -f1)"
    mkdir -p "$DEB_STAGE/DEBIAN"
    cat > "$DEB_STAGE/DEBIAN/control" <<CONTROL
Package: $APP_ID
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $INSTALLED_SIZE
Maintainer: NEXORA Studios <noreply@nexora-studios.tech>
Depends: libc6, libgcc-s1, libstdc++6, libfontconfig1, libfreetype6, libwayland-client0, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libxcb1, libvulkan1, libgl1, libegl1
Description: Live desktop landscape wallpaper for KDE Plasma
 Islet (栖屿) is a native Rust live-wallpaper app for KDE Plasma 6 desktops.
 Icons on the current screen shape the scene and update as they move. Includes
 four themes (Sunrise, Greenfield, Rainforest, Maple), a native settings window, tray icon, and
 a KDE Plasma wallpaper plugin bridge.
CONTROL
    DEB_FILE="$OUT/islet_${VERSION}_${DEB_ARCH}.deb"
    dpkg-deb --build --root-owner-group "$DEB_STAGE" "$DEB_FILE" >/dev/null
    echo "    $DEB_FILE"
else
    echo "warning: dpkg-deb not found; skipping .deb package" >&2
fi

# ---------- RPM package (Fedora / openSUSE / RHEL KDE) ----------
if command -v rpmbuild >/dev/null 2>&1; then
    echo "==> Staging RPM package for $RPM_ARCH"
    RPM_TMP="$(mktemp -d "${TMPDIR:-/tmp}/islet-rpm.XXXXXX")"
    mkdir -p "$RPM_TMP/top" "$RPM_TMP/stage"
    cp -a "$SYS_STAGE/usr" "$RPM_TMP/stage/"
    SPEC="$RPM_TMP/$APP_ID.spec"
    cat > "$SPEC" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
Name: $APP_ID
Version: $VERSION
Release: 1
Summary: Live desktop landscape wallpaper for KDE Plasma
License: Proprietary
URL: https://nexora-studios.tech
BuildArch: $RPM_ARCH
AutoReqProv: no
Requires: libc.so.6()(64bit), libgcc_s.so.1()(64bit), libstdc++.so.6()(64bit), libfontconfig.so.1()(64bit), libfreetype.so.6()(64bit), libwayland-client.so.0()(64bit), libxkbcommon.so.0()(64bit), libX11.so.6()(64bit), libxcb.so.1()(64bit), libvulkan.so.1()(64bit), libGL.so.1()(64bit), libEGL.so.1()(64bit), libQt6Core.so.6()(64bit), libQt6Gui.so.6()(64bit), libQt6Qml.so.6()(64bit), libQt6Quick.so.6()(64bit)
%description
Islet (栖屿) is a native Rust live-wallpaper app for KDE Plasma 6 desktops.
Icons on the current screen shape the scene and update as they move. Includes
four themes (Sunrise, Greenfield, Rainforest, Maple), a native settings window, tray icon, and
a KDE Plasma wallpaper plugin bridge.
%prep
%install
mkdir -p "%{buildroot}"
cp -a "%{stage_dir}/usr" "%{buildroot}/"
%files
/usr/bin/islet
/usr/share/applications/$APP_ID.desktop
/usr/share/icons/hicolor/512x512/apps/$APP_ID.png
/usr/share/icons/hicolor/48x48/apps/$APP_ID.png
/usr/share/icons/hicolor/32x32/apps/$APP_ID.png
/usr/share/icons/hicolor/16x16/apps/$APP_ID.png
/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg
/usr/share/plasma/wallpapers/$PLUGIN_ID
/usr/share/doc/$APP_ID
SPEC
    rpmbuild --quiet --define "_topdir $RPM_TMP/top" \
        --define "stage_dir $RPM_TMP/stage" \
        -bb "$SPEC" >/dev/null
    RPM_FILE="$OUT/islet-${VERSION}-1.${RPM_ARCH}.rpm"
    cp "$RPM_TMP"/top/RPMS/$RPM_ARCH/*.rpm "$RPM_FILE"
    rm -rf "$RPM_TMP"
    echo "    $RPM_FILE"
else
    echo "warning: rpmbuild not found; skipping .rpm package" >&2
fi

# ---------- Arch Linux package (.pkg.tar.zst) ----------
echo "==> Staging Arch Linux package for $ARCH"
mkdir -p "$ARCH_STAGE"
cp -a "$SYS_STAGE/usr" "$ARCH_STAGE/"
ARCH_SIZE="$(du -sb "$ARCH_STAGE/usr" | cut -f1)"
cat > "$ARCH_STAGE/.PKGINFO" <<PKGINFO
# Generated by Islet package.sh
pkgname = $APP_ID
pkgbase = $APP_ID
pkgver = ${VERSION}-1
pkgdesc = Live desktop landscape wallpaper for KDE Plasma
url = https://nexora-studios.tech
builddate = $(date +%s)
packager = NEXORA Studios <noreply@nexora-studios.tech>
size = $ARCH_SIZE
arch = $ARCH
license = proprietary
depend = glibc
depend = gcc-libs
depend = fontconfig
depend = freetype2
depend = wayland
depend = libxkbcommon
depend = libxkbcommon-x11
depend = libx11
depend = libxcb
depend = vulkan-icd-loader
depend = libglvnd
depend = qt6-base
depend = qt6-declarative
PKGINFO
ARCH_FILE="$OUT/islet-${VERSION}-1-${ARCH}.pkg.tar.zst"
tar -C "$ARCH_STAGE" --owner=0 --group=0 --numeric-owner \
    -cf - .PKGINFO usr | zstd -"$ZSTD_LEVEL" -T0 -q -f -o "$ARCH_FILE"
echo "    $ARCH_FILE"

# ---------- checksums ----------
(
    cd "$OUT"
    rm -f SHA256SUMS
    find . -maxdepth 1 -type f \
        \( -name '*.tar.zst' -o -name '*.deb' -o -name '*.rpm' -o -name '*.pkg.tar.zst' \) \
        -printf '%f\n' | sort | xargs -r sha256sum > SHA256SUMS
)
echo "==> Artifacts in $OUT"
ls -lh "$OUT"
