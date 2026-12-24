# Islet · 栖屿

让桌面图标栖息的一小片风景。

Islet 是一个面向 **Linux KDE Plasma 6** 的原生 Rust 动态壁纸应用。桌面图标所在的位置决定场景形状，图标移动时风景会平滑跟随。

## 特性

- 四个内置主题：**晨湾（Sunrise）**、**青野（Greenfield）**、**雨林（Rainforest）**、**枫林（Maple）**
- 根据当前屏幕的桌面图标位置实时生成场景，支持多显示器
- 原生设置窗口：实时预览、参数调节、中文 / English、亮暗色、自启动
- KDE Plasma 6 壁纸插件，支持 Wayland 与 X11
- 托盘图标与菜单
- 提供 `.tar.zst`、`.deb`、`.rpm` 与 Arch Linux `.pkg.tar.zst` 安装包
- 支持自定义主题包（`theme.json` + `shader.wgsl` + `preview.png`），内置主题也以主题包提供

## 自定义主题

把主题包放到 `~/.local/share/islet/themes/<id>/`，重启应用即可加载。格式、WGSL 接口和
限制见 [`docs/theme-packages.md`](docs/theme-packages.md)，可复制的起点见
[`assets/theme-template/`](assets/theme-template/)。

## 运行

```bash
cargo run -p islet-app -- --host     # 启动壁纸、设置窗口与托盘
cargo run -p islet-app -- --settings # 只打开设置窗口
```

## 构建与测试

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## 打包

```bash
cargo build --release --locked -p islet-app
./packaging/kde-plasma-wallpaper-plugin/build.sh
./packaging/linux/package.sh 0.1.0
```

安装与发布说明见 [`packaging/linux/README.md`](packaging/linux/README.md)。
