# crates/

Islet workspace 按职责分层，crate 包名保持不变：

```text
crates/
├── app/                  islet-app（唯一可执行入口）
├── core/                 与平台/UI 无关的基础 crate
│   ├── protocol/         islet-protocol
│   ├── config/           islet-config
│   ├── i18n/             islet-i18n
│   ├── scene-core/       islet-scene-core
│   ├── assets/           islet-assets
│   └── share/            islet-share
├── themes/               两个主题运行时
│   ├── theme-sunrise/      islet-theme-sunrise
│   └── theme-greenfield/     islet-theme-greenfield
├── render/               islet-render（wgpu + WGSL）
├── platform/             桌面平台适配
│   ├── platform-api/     islet-platform-api
│   ├── platform-linux/   islet-platform-linux（当前发布平台）
│   ├── platform-macos/   islet-platform-macos（保留）
│   └── platform-win/     islet-platform-win（保留）
└── ui/
    └── settings-ui/      islet-settings-ui
```

依赖方向：`app` → `render` / `themes` / `platform` / `ui` / `core`；
`platform-*` 仅依赖 `platform-api` 与 `protocol`；`core` 不依赖上层 crate。
当前发布的唯一目标平台是 Linux x86_64 KDE Plasma 6。
