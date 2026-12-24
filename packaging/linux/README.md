# Islet for Linux KDE Plasma

Current release support is **Linux x86_64 with KDE Plasma 6** (Wayland preferred, X11 also
supported by the wallpaper bridge). Windows and macOS code remains in the workspace but is not
packaged or published yet.

## Release artifacts

Each `v*` tag release publishes:

- `islet-<version>-linux-x86_64.tar.zst` — portable tree with `bin/islet`, desktop entry,
  icons, the KDE Plasma wallpaper package, `install.sh`, `uninstall.sh`, `README.md` and
  `LICENSES/Proprietary.txt`
- `islet_<version>_amd64.deb` — Debian/Ubuntu/Kubuntu package
- `islet-<version>-1.x86_64.rpm` — Fedora / openSUSE / RHEL KDE package
- `islet-<version>-1-x86_64.pkg.tar.zst` — Arch Linux / Manjaro / CachyOS
  pacman package
- `islet-kde-wallpaper-plugin-<version>.tar.zst` — standalone KPackage for
  `kpackagetool6 --type Plasma/Wallpaper --install`
- `SHA256SUMS`

All three system packages install the same payload: `/usr/bin/islet`, the desktop entry
`tech.nexora-studios.islet.desktop`, hicolor icons, the KDE Plasma wallpaper package at
`/usr/share/plasma/wallpapers/org.islet.wallpaper/`, and theme package documentation/template
under `/usr/share/doc/tech.nexora-studios.islet/`.

Custom theme packages are loaded from `~/.local/share/islet/themes/<id>/`; see
`docs/theme-packages.md` (or the installed `theme-packages.md`) for the format and WGSL ABI.

## Install

### Debian / Ubuntu / Kubuntu

```bash
sudo apt install ./islet_0.1.0_amd64.deb
islet --host
```

### Fedora / openSUSE KDE

```bash
sudo dnf install ./islet-0.1.0-1.x86_64.rpm
# or: sudo zypper install ./islet-0.1.0-1.x86_64.rpm
islet --host
```

### Arch Linux / Manjaro / CachyOS

```bash
sudo pacman -U ./islet-0.1.0-1-x86_64.pkg.tar.zst
islet --host
```

### Portable tarball

```bash
tar --zstd -xf islet-0.1.0-linux-x86_64.tar.zst
cd islet-0.1.0-linux-x86_64
./install.sh                 # installs into ~/.local
# or: PREFIX=/usr/local ./install.sh
```

Then pick **Islet** in `Desktop right-click → Configure Desktop and Wallpaper → Wallpaper type`.
If Plasma has not refreshed its wallpaper list yet:

```bash
systemctl --user restart plasma-plasmashell.service
```

## Build from source

```bash
cargo build --release --locked -p islet-app
./packaging/kde-plasma-wallpaper-plugin/build.sh
./packaging/linux/package.sh 0.1.0
```

Requirements on Ubuntu 24.04 are installed by `.github/actions/linux-deps/action.yml`
(Wayland/X11/xkbcommon/fontconfig/Vulkan development headers, Qt6 Base/Declarative for the
Plasma wallpaper plugin, plus `zstd` and `rpm` for packaging).

Packaging tools needed by `package.sh`: `zstd` for `.tar.zst`/Arch packages, `dpkg-deb` for
`.deb`, and `rpmbuild` for `.rpm` (the latter two are skipped with a warning if missing).

## CI / Release

- `.github/workflows/ci.yml` runs formatting, clippy (`-D warnings`), workspace tests, the Qt6
  wallpaper plugin build and a core self-check on `ubuntu-24.04`.
- `.github/workflows/release.yml` runs on `v*` tags (or manual dispatch), builds the release
  binary and plugin, packages the tarball/deb/KPackage, and creates a GitHub Release with all
  artifacts and `SHA256SUMS`.
