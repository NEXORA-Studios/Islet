# 自定义主题包

Islet 的主题全部由「主题包」定义，内置的 **晨湾（`sunrise`）**、**青野（`greenfield`）**、**雨林（`rainforest`）**、**枫林（`maple`）** 也以主题包形式提供（编译进程序作为内置包）。用户可以在用户数据目录放置自己的主题包，无需重新编译。
设置窗口会自动监听用户主题目录，增删或更新有效的主题包后会刷新主题卡片与参数列表。

## 安装位置

Linux（KDE Plasma）：

```text
~/.local/share/islet/themes/<theme-id>/
├── theme.json       # 必需：主题清单
├── shader.wgsl      # 必需：场景着色器
└── preview.png      # 可选：设置页缩略图
```

用户目录遵循 `XDG_DATA_HOME`（默认 `~/.local/share`）。应用启动时扫描该目录；新增或修改
主题包后重启 `islet --host`（以及设置窗口）即可生效。

约束：

- 每个子目录是一个主题包，目录名可以任意，但 `theme.json` 中的 `id` 必须唯一
- 不允许与内置主题或其他用户主题同名（重复 `id` 会被拒绝并忽略）
- 第三方主题必须使用 `"engine": "generic"`；`sunrise` / `greenfield` 引擎保留给内置包
- `shader`、`preview` 路径只能是主题包目录内的相对路径

## theme.json

```json
{
  "schema": 1,
  "id": "my-theme",
  "engine": "generic",
  "name": { "zh-CN": "我的主题", "en": "My Theme" },
  "description": { "zh-CN": "主题说明", "en": "Theme description" },
  "adaptive": true,
  "default_seed": 1234,
  "shader": "shader.wgsl",
  "preview": "preview.png",
  "field": {
    "sigma_key": "sigma",
    "sigma_default": 96.0,
    "warp_key": "warp",
    "warp_default": 34.0
  },
  "groups": [
    {
      "name": { "zh-CN": "场景", "en": "Scene" },
      "params": [
        {
          "key": "sigma",
          "type": "slider",
          "label": { "zh-CN": "范围", "en": "Range" },
          "hint": { "zh-CN": "说明", "en": "Hint" },
          "unit": { "zh-CN": "px", "en": "px" },
          "min": 32.0,
          "max": 200.0,
          "step": 1.0,
          "default": 96.0,
          "format": "number"
        },
        {
          "key": "mode",
          "type": "options",
          "label": { "zh-CN": "模式", "en": "Mode" },
          "options": [
            { "zh-CN": "柔和", "en": "Soft" },
            { "zh-CN": "鲜明", "en": "Vivid" }
          ],
          "default": 1
        }
      ]
    }
  ]
}
```

字段说明：

- `schema`：当前只支持 `1`
- `id`：小写字母、数字、`.`、`_`、`-`，最长 64；会作为配置和内部主题 id
- `name` / `description`、`groups[].name`、`params[].label` / `hint` / `unit`、`options`：
  使用 `{ "zh-CN": "...", "en": "..." }` 内联多语言文案，也支持字符串作为所有语言共用的文本。
  内置与第三方主题包的多语言文案都直接保存在各自的 `theme.json` 中
- `adaptive`：为 `true` 时内置隐式参数 `adaptive`（1 开 / 0 关），关闭后图标不参与距离场
- `default_seed`：首次使用时的默认随机种子（省略则按 id 计算）
- `field`：驱动图标距离场的参数。`sigma_key` 指定控制范围参数，`warp_key` 可设为
  `null` 使用固定 `warp_default`
- `groups[].params[]`：
  - `type: "slider"`：`min`、`max`、`step`、`default` 必填；`format` 可取
    `number` / `percent` / `times`
  - `type: "options"`：`options` 至少 2 项
  - 通用引擎最多 15 个参数
- `preview`：可选 PNG；缺省时设置页使用纯色占位卡片

## 通用 WGSL 接口

第三方主题使用稳定的通用着色器接口。WGSL 在加载时会经过 naga 解析与校验，必须包含
`vs_main` 与 `fs_main` 入口。

绑定布局与内置主题一致：

```wgsl
@group(0) @binding(0) var t_noise: texture_2d<f32>; // 256×256 可平铺 RGBA 噪声
@group(0) @binding(1) var t_from: texture_2d<f32>;  // 形变前图标距离场 (R16Float)
@group(0) @binding(2) var t_to: texture_2d<f32>;    // 形变后图标距离场 (R16Float)
@group(0) @binding(3) var s_linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;
```

Uniform 块固定 96 字节：

```wgsl
struct Uniforms {
    res: vec4<f32>, // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,  // scale, seed, field_step (5.0), morph_mix (0..1)
    p1: vec4<f32>,  // time_secs, param[0], param[1], param[2]
    p2: vec4<f32>,  // param[3..7]
    p3: vec4<f32>,  // param[7..11]
    p4: vec4<f32>,  // param[11..15]
};
```

- 参数按 `theme.json` 中 `groups[].params[]` 的声明顺序依次填入
- 片段坐标：`p = frag.xy / u.p0.x`（左上角为原点，逻辑像素）
- 距离场采样（`s < 0` 表示图标内部/陆地，`s > 0` 表示水域/天空）：

```wgsl
let uv = clamp((p / u.p0.z + 0.5) / u.res.zw, vec2<f32>(0.0), vec2<f32>(1.0));
let a = textureSampleLevel(t_from, s_linear, uv, 0.0).r;
let b = textureSampleLevel(t_to, s_linear, uv, 0.0).r;
let s = mix(a, b, u.p0.w);
```

完整可运行的起点见 [`assets/theme-template/`](../assets/theme-template/)：
把该目录复制为 `~/.local/share/islet/themes/example-theme/` 并修改 `id`、文案与 shader
即可。

## 限制

- 只支持 WGSL 着色器，不执行任意本地代码
- 通用引擎最多 15 个参数（时间占用独立 uniform 分量）
- `theme.json` ≤ 1 MiB，shader ≤ 1 MiB，preview ≤ 8 MiB
- 主题包在进程启动时加载；修改后需要重启 `islet --host`
- 内置的 `sunrise` / `greenfield` 引擎保留给内置主题包
