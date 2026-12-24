# Islet KDE Plasma wallpaper plugin bridge (Plasma 6)

This package lets KDE Plasma display frames rendered by the native Rust Islet engine as the
desktop wallpaper. Icons remain drawn by Plasma on top.

## Architecture

- `islet --wallpaper` runs headless (no window, no WebView), renders the active theme offscreen
  with wgpu and publishes RGBA8 frames into `$XDG_RUNTIME_DIR/islet/frame.rgba`
  (`crates/platform/platform-linux/src/plasma.rs` documents the 64-byte header).
- `src/` contains a minimal Qt6 `QQuickPaintedItem` (`IsletBridgeItem`) that memory-maps that
  file and paints the latest frame at ~30 fps. This is the only non-Rust adapter; it contains no
  theme or rendering logic.
- `contents/ui/main.qml` is a Plasma 6 `WallpaperItem` that fills the background with the bridge.
- `build.sh` builds the small Qt6 plugin and places it inside `contents/ui/islet/` so the
  wallpaper package is self-contained (no manual QML import paths needed).

## Build & install (per-user, no root)

```bash
# 1. Build the QML plugin into the wallpaper package (contents/ui/islet)
./packaging/kde-plasma-wallpaper-plugin/build.sh

# 2. Install or upgrade the wallpaper package for the current user
kpackagetool6 --type Plasma/Wallpaper --install packaging/kde-plasma-wallpaper-plugin
# if already installed:
kpackagetool6 --type Plasma/Wallpaper --upgrade packaging/kde-plasma-wallpaper-plugin

# 3. Start the frame publisher (or run the installed app in wallpaper mode)
./target/release/islet --wallpaper

# 4. Choose "Islet" as wallpaper in Plasma:
#    Desktop right-click → Configure Desktop and Wallpaper → Wallpaper type: Islet
#    (or via plasma-apply-wallpaperplugin org.islet.wallpaper if available)
```

> Upgrading an installed package may require re-selecting the wallpaper or restarting
> `plasmashell` (for example `systemctl --user restart plasma-plasmashell.service`) before
> Plasma reloads the QML.

Uninstall:

```bash
kpackagetool6 --type Plasma/Wallpaper --remove org.islet.wallpaper
rm -f packaging/kde-plasma-wallpaper-plugin/contents/ui/islet/libisletbridgeplugin.so
rm -f packaging/kde-plasma-wallpaper-plugin/contents/ui/islet/qmldir
```

The generic X11 desktop-window backend (`crates/platform/platform-linux/src/x11.rs`) is used for
non-KDE X11 desktops; KDE Plasma should use this plugin bridge because its containment draws
wallpaper and desktop icons in one window.
