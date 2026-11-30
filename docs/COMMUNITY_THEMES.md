# Kiseki Terminal v2 — 社区主题包开发指南

**简体中文** · [English](./COMMUNITY_THEMES.en.md) · [用户指南目录](./guides/README.md)

本文档说明如何从零创建、导入、校验、调试并在本地安装及发布符合 **Kiseki Terminal v2** 规范的社区主题包（涵盖 **Terminal 终端主题**、**Coding Agent 主题** 与 **Universal 双栖主题**）。

> **关于社区市场（Kiseki Gallery）**：Kiseki Gallery 随 **`v2.0.0`** 同步上线（完整架构见 [RFC-0006](./rfc/0006-community-theme-gallery.md)）。首次上架只需向独立索引仓 `nerv-base/kiseki-themes` 提交 **1 个独立 YAML 文件 PR**（`data/themes/<owner>/<id>.yml`，`<owner>` 为小写 GitHub 用户名/组织名），**必填中英双语 `description.en` 与 `description.zh`**，不设仓库创建时长门槛；市场规范标识为 `@<owner>/<id>`（允许不同作者为同一角色发布各自版本，互不抢注，且无重名冲突时用户可简写短 ID）。合入后你只需在自己仓库发 Tag/Release 或推送默认分支，市场定时探测会自动校验并更新，**后续发版永远无需再提 PR**。推荐同时在 `manifest.json` 填写 `subtitleI18n: { "en": "...", "zh": "..." }`，让本地和 `github:` 直装用户同样获得双语简介。

---

## 1. 快速上手（30 秒创建或导入并验证）

### 方式 A：从零生成合规脚手架

```bash
# 1. 生成暗色终端主题脚手架（加 --with-shader 同时生成 GLSL + HLSL 模板）
kiseki theme init tokyo-midnight \
  --name "Tokyo Midnight" \
  --author "Your Name" \
  --appearance dark \
  --with-shader

# 如需浅色主题，使用 --appearance light
# kiseki theme init sakura-daylight --appearance light

# 如需制作 Coding Agent 专精或双栖主题，使用 --category 与 --tuned-for
kiseki theme init tsukimi-ink \
  --name "Tsukimi Ink" \
  --author "Your Name" \
  --category agent \
  --tuned-for claude-code,opencode,codex

# 2. 执行完整校验（目录白名单 + JSON Schema + naga Shader 编译与复杂度预算 + WCAG 2.1）
kiseki theme validate ./tokyo-midnight

# 3. 安装到本地社区主题目录并启用
kiseki theme install ./tokyo-midnight
kiseki use tokyo-midnight
```

### 方式 B：从已有单 Agent 主题一键升维导入

如果你已有现成的 **Claude Code JSON**、**OpenCode JSON** 或 **TextMate `.tmTheme`**（Codex / bat / VS Code 等通用格式），可直接转换为跨 Agent、跨终端的标准 Kiseki 主题包，并自动补齐缺失槽位与 WCAG 对比度修复：

```bash
kiseki theme import --from claude-code ./my-claude-theme.json --id my-agent-theme --author "Your Name"
kiseki theme import --from opencode ./my-opencode-theme.json --category universal
kiseki theme import --from tmtheme ./Nord.tmTheme --id nord-agent

# 校验并安装
kiseki theme validate ./my-agent-theme
kiseki theme install ./my-agent-theme && kiseki use my-agent-theme
```

修改主题内容后，重新安装覆盖只需加 `--force`：

```bash
kiseki theme validate ./tokyo-midnight && kiseki theme install ./tokyo-midnight --force
kiseki use tokyo-midnight
```

---

## 2. 主题包目录规范（严格白名单沙箱）

为确保第三方主题绝对安全，Kiseki 采用**严格白名单目录结构**（RFC-0004 §4.2）。任何不在白名单内的文件、符号链接或可执行脚本都会被 `kiseki theme validate` 直接拒绝：

```text
my-theme/
├── manifest.json         # 必填：身份元数据、双语副标题、category/tunedFor、声明层与来源证明
├── tokens.json           # 必填：5 层语义 Design Tokens（仅 L1 palette 必填）
├── LICENSE               # 必填：主题包开源许可证文本（如 MIT / Apache-2.0）
├── CREDITS.md            # 必填：壁纸、Shader 与字体来源/授权声明
├── assets/
│   ├── logo.txt          # 可选：Fastfetch ASCII/TrueColor Logo（<= 32 KiB，仅允许 SGR 转义）
│   └── wallpaper.png     # 可选：壁纸图片（.png / .jpg / .jpeg / .webp，宽高 <= 8192px）
├── previews/
│   ├── preview.png       # 可选：主展示预览图（官网 Gallery 卡片 + 终端内 `kiseki pick` / `theme info` 实机截图预览）
│   └── agent.png         # 可选：Coding Agent TUI 预览图（双栖主题可在 manifest.previews 分别指向）
└── shaders/
    ├── live.glsl         # 可选：Ghostty 参数化 GLSL 模板（<= 256 KiB）
    └── live.hlsl         # 可选：Windows Terminal 参数化 HLSL 模板（<= 256 KiB）
```

### 安全与体积硬限制

| 规则 | 限制 |
| :--- | :--- |
| 文件总数 / 总解包体积 | 最多 `64` 个文件，总大小 `<= 30 MiB` |
| 严禁符号链接与特殊文件 | 任意 symlink、FIFO、设备节点立即拒收 |
| 严禁可执行脚本 | 拒绝 `.sh` / `.zsh` / `.bash` / `.fish` / `.ps1` / `.bat` / `.cmd` / `.py` / `.lua` / `.js` / `.exe` 等 |
| Logo 终端安全审计 | `assets/logo.txt` 仅允许标准 SGR 颜色转义（`\x1b[...m`），禁止 OSC/CSI 光标劫持或终端命令注入 |
| 图片安全限制 | 仅允许 `.png` / `.jpg` / `.jpeg` / `.webp`，单边最大 `8192 px` |

---

## 3. 双语元数据（`manifest.json` 与 Gallery 条目）

为了让中英文用户都能在官网、CLI 和 TUI 中看到清晰本地化的卡片并支持跨语言搜索：

- **`manifest.json`**（`nameI18n` 可选，适合二次元角色/意象主题，未填则自动回退 `name`；`subtitleI18n` 推荐填写）：
  ```json
  "name": "Tokyo Midnight",
  "nameI18n": {
    "en": "Tokyo Midnight",
    "zh": "东京午夜"
  },
  "subtitle": "Deep indigo city-pop palette with live glow",
  "subtitleI18n": {
    "en": "Deep indigo city-pop palette with live glow",
    "zh": "深靛蓝都市夜景配色，带柔和动态流光"
  }
  ```
- **`nerv-base/kiseki-themes/data/themes/<owner>/<id>.yml`**（Gallery CI 强制校验双语简介与 `<owner>` 匹配 `repo` 拥有者；`name` 字段可选，默认自动读取 `manifest.json` 中的 `name` / `nameI18n`）：
  ```yaml
  id: tokyo-midnight
  repo: alice/kiseki-tokyo-midnight
  subpath: .
  track: releases
  # 可选：覆盖展示标题（省略则自动读取 manifest.json 的 name / nameI18n）
  name:
    en: Tokyo Midnight
    zh: 东京午夜
  description:
    en: Deep indigo city-pop palette with subtle live shader glow.
    zh: 深靛蓝都市夜景配色，带柔和动态流光 Shader。
  ```

---

## 4. 5 层语义 Token 体系（`tokens.json`）

完整 JSON Schema 见 [schemas/manifest.v1.schema.json](../schemas/manifest.v1.schema.json) 与 [schemas/tokens.v1.schema.json](../schemas/tokens.v1.schema.json)（详细设计见 [RFC-0002](./rfc/0002-theme-schema-and-tokens.md) 与 [RFC-0007](./rfc/0007-coding-agent-themes.md)）。

| 层级 | 键名 | 是否必填 | 作用 |
| :--- | :--- | :---: | :--- |
| **L1** | `palette` | **必填** | `surfaces`（8 级暗/亮阶）、`text`、`accents`、`semantic`、`interaction`、`ansi`（16 色） |
| **L2** | `syntax` / `diff` / `ui` / `markdown` / `agent` | 可选 | 19 项代码语法色、Diff 行/词级色、窗口/标签/状态栏 Chrome、Markdown 排版色与 Coding Agent 语义槽；省略时由引擎从 L1 在 OKLCH 空间确定性推导 |
| **L3** | `atmosphere` | 可选 | 窗口透明度/模糊/内边距/Mica、壁纸路径/对齐/安全区（`codeSafeZone`）、动态 Shader 模板与参数 |
| **L4** | `typography` | 可选 | 推荐字体栈（使用 Font Catalog ID 如 `jetbrains-mono-nf`）、字号、行高、连字 |
| **L5** | `overrides` | 可选 | 声明式终端光标样式、Prompt 预设（`tactical-bar` / `shrine-ribbon` / `cinematic-line` / `pixel-frame` / `bubble-pill` / `minimal`）、fzf/eza 符标、Fastfetch 标题与字段名，以及单 Agent 白名单纯色精修（`claudeCode` / `opencode` / `pi`） |

> **零代码执行约束**：L5 `overrides.prompt` 仅支持声明式颜色与文字徽章，严禁注入 Oh My Posh `command` 段或 Starship `[custom.*]` 命令；L5 单 Agent 覆写仅接受受校验的 `#RRGGBB` 色值与白名单枚举。

### WCAG 2.1 对比度门禁

`kiseki theme validate` 会自动计算关键配色对的 WCAG 2.1 对比度：
- 主文本 `text.primary` / 选区 / 光标文本 / Markdown 正文与 Agent 关键可读槽位必须达到 **AA 最低门禁**（阻断级错误）；
- ANSI 彩色与语法色若偏低会给出警告提示；
- 当用户切换到 `kiseki profile accessibility` 时，引擎会自动沿 OKLCH 亮度轴将所有前景色提升至 **WCAG AAA (7.0:1)** 并关闭壁纸与 Shader。

---

## 5. Coding Agent 与双栖主题（RFC-0007）

Kiseki 采用**上层二元分类 + 底层多 Agent 原生编译**：你只需编写一套标准语义包，引擎即可同时编译为 OpenCode、Claude Code、Codex CLI、Pi、Gemini CLI、Charm Crush 与 `agy` 的原生主题。

### `manifest.json` 增量字段

```json
{
  "category": "agent",
  "tunedFor": ["claude-code", "opencode", "codex"],
  "layers": ["palette", "syntax", "ui", "markdown", "agent", "typography"],
  "preview": "previews/preview.png",
  "previews": {
    "terminal": "previews/terminal.png",
    "agent": "previews/agent.png"
  }
}
```

- `category`：`"terminal"`（默认）| `"agent"` | `"universal"`（双栖主题，`kiseki use` 同时更新终端与 Agent 槽位）。
- `tunedFor`：白名单枚举 `["opencode", "claude-code", "codex", "pi", "gemini-cli", "crush", "agy"]`，仅用于能力披露与市场筛选，**不会阻止其他 Agent 使用你的主题**。
- `previews`：双栖主题可同时提供 `terminal` 与 `agent` 两张截图，官网 Gallery 详情卡会自动出现「终端 / Agent」双预览切换。

### `agent.surfaceMode` 透底合成策略

在 `tokens.json` 的 `agent` 块中可声明默认画布策略：
- 省略时：若主题带有 L3 壁纸或动态 Shader，引擎默认推导为 `"transparent"`（透出终端壁纸与分层 Shader）；否则默认 `"solid"`（实心层级底色）。
- 用户随时可通过 `kiseki agent surface auto|transparent|solid` 覆盖。

### 三档渐进创作路径

1. **极简作者**：仅填 L1 `palette` → 引擎自动推导 `markdown` / `agent` / `diff` 全部槽位，一次覆盖全部 7 个 Coding Agent。
2. **单主力作者**：在你常用的 Agent（如 Claude Code）里实测微调并截图，在 `manifest.json` 填写 `"tunedFor": ["claude-code"]` 即可上架。
3. **旗舰精修作者**：完整手调 `markdown` / `agent` / `diff`，并在 `overrides.claudeCode` / `overrides.opencode` / `overrides.pi` 中精修单家独有视觉键。

---

## 6. 参数化 Shader 开发指南（GLSL / HLSL）

每个主题只需提供 **1 份 `shaders/live.glsl`**（Ghostty）与 **1 份 `shaders/live.hlsl`**（Windows Terminal），切勿硬编码主题颜色或为 `eco/balanced/ultra` 写三份副本。

编译期 `kiseki-shader` 会自动向模板顶部注入以下宏与辅助函数：

- **颜色宏**（GLSL 为 `vec3(...)`，HLSL 为 `float3(...)`）：`KISEKI_BASE_BG`、`KISEKI_ACCENT_PRIMARY`、`KISEKI_ACCENT_SECONDARY`
- **档位与环境宏**：`KISEKI_QUALITY_LEVEL`（`1` = Eco，`2` = Balanced，`3` = Ultra）、`KISEKI_BG_OPACITY`、`KISEKI_WINDOW_ALPHA`、`KISEKI_SAFE_ZONE_SIDE`（`0` = none、`1` = left、`2` = right、`3` = center）、`KISEKI_SAFE_ZONE_START_X`、`KISEKI_SAFE_ZONE_END_X`、`KISEKI_NARROW_FADE_ASPECT`、`KISEKI_IS_LIGHT`（暗色 `0`，浅色 `1`）、`KISEKI_Y_IS_DOWN`（宿主原生 Y 轴向下为 `1`，Linux OpenGL 桥接为 `0`）
- **自定义参数宏**：`tokens.json` 里 `atmosphere.shader.params` 中的 `camelCase` 键自动转为 `KISEKI_PARAM_<SCREAMING_SNAKE>`（例如 `pulseSpeed` → `KISEKI_PARAM_PULSE_SPEED`；`#RRGGBB` 颜色参数在 GLSL 中自动展开为 `vec3(...)`，在 HLSL 中自动展开为 `float3(...)`）
- **HLSL 专用壁纸几何宏**：`KISEKI_WALLPAPER_ANCHOR`、`KISEKI_WALLPAPER_CONTAIN`、`KISEKI_WALLPAPER_FILL`（由 `atmosphere.wallpaper.fit` / `alignment` 推导，供 `kiseki_wallpaper_uv()` 使用）
- **辅助函数**：
  - `kiseki_narrow_factor(res)`（GLSL / HLSL 共有）：在窄分屏时平滑淡出右侧立绘与特效
  - `kiseki_dip_unit(res)`（GLSL）/ `kiseki_dip_unit(res, scale)`（HLSL）：返回 DIP 归一化参考像素尺度，保持不同 DPI 屏幕下的特效观感一致
  - `kiseki_bg_mask(term, uv)`（仅 GLSL）：结合 `codeSafeZone`（完整支持 `left` / `right` / `center` / `none`）区分纯背景区域与文字字形，防止单通道后处理光效糊掉代码
  - `kiseki_wallpaper_uv(uv, screenSize, imgSize, coverage, texelPerPx)`（仅 HLSL）：根据主题的 `wallpaper.fit` 和 `wallpaper.alignment` 返回采样坐标。两个尺寸都使用大于零的像素数；壁纸不透明度乘以输出的 `coverage` 即可保留 `contain` 的留白，省略配置时沿用 Windows Terminal 默认的 `cover` 和 `center`。推荐像官方模板一样结合 `shaderTexture.GetDimensions(texW, texH)`、`uv = saturate(pos.xy / texSize)` 与 `shaderTexture.Load(int3(pos.xy, 0))` 以确保高分屏 4K 下文字像素级锐利。

### 坐标系约定与跨平台桥接

- **全平台统一采用左上角原点（Top-Left，`y = 0.0` 为屏幕顶部、`y = 1.0` 为屏幕底部）**：
  - **Windows Terminal（HLSL / Direct3D 11）**：`tex.y` 与 `pos.xy / texSize` 原生以左上角为原点（`0` 顶 → `1` 底）。
  - **Ghostty on macOS（Metal 后端）**：Ghostty 在 Metal 后端中 `custom_shader_y_is_down = true`，`fragCoord.y = 0`（`uv.y = 0`）原生位于顶部、`1.0` 位于底部。
  - **Ghostty on Linux（OpenGL 后端）**：Ghostty 的 OpenGL 后端原生为左下角原点（`custom_shader_y_is_down = false`），`kiseki-shader` 在编译 Linux 产物时会自动注入零入侵桥接层（翻转传入 `mainImage` 的 `fragCoord.y` 并将 `texture(iChannel0, uv)` 自动映射回 OpenGL 纹理空间），因此模板仍只需按左上角原点编写。
  - **官网 WebGL2 实时预览**：同样在宿主页眉中将 `fragCoord.y` 归一化为左上角原点（`0` 顶 → `1` 底）。
- **移植 HLSL → GLSL 时请勿按传统 Shadertoy/OpenGL 习惯手动加 `1.0 - uv.y`**：所有 Kiseki 模板均直接使用 `uv.y = 0` 为顶部、`uv.y = 1` 为底部；在 `live.glsl` 中额外做 `1.0 - uv.y` 会导致特效在全平台上下颠倒（`kiseki theme validate` 也会对此发出 `shader.parity.y-flip-mismatch` 告警）。

### 档位声明与静态校验红线

- **显式声明支持的动态档位**：`tokens.json#atmosphere.shader.profiles` 省略时默认仅启用 `["eco", "balanced"]`（除非 `defaultProfile` 为 `"ultra"`）。若模板实现了 `#if KISEKI_QUALITY_LEVEL >= 3` 分支，务必在 `tokens.json` 中声明 `"profiles": ["eco", "balanced", "ultra"]`，否则 `kiseki profile ultra` 与 `kiseki theme validate` 都不会进入 Ultra 分支（校验器会给出 `shader.profile.undeclared-ultra` 提示）。
- `kiseki theme validate` 会对主题声明的每个动态档位执行校验：**GLSL** 会同时对 macOS Metal 与 Linux OpenGL 桥接两份产物执行内嵌 `naga` 解析校验 + 静态 Lint / TDR 预算；**HLSL** 通过内置预处理器展开 + Windows Terminal 必需符号/结构检查 + 静态 Lint / TDR 预算；同时通过 `check_shader_parity` 检查 GLSL / HLSL 间的参数、坐标系翻转与核心宏漂移：
  1. **禁止反向 `smoothstep(a, b, x)`**（必须保证 `a < b`，避免跨 GPU 未定义行为）；
  2. **禁止裸除法除 `alpha`**（反预乘必须写 `texel.rgb / max(texel.a, 0.001)`）；
  3. **禁止动态/无限循环**，纹理采样与循环次数不得超过各档位 TDR 预算（`eco`：源码 ≤ 32 KiB、采样 ≤ 4、循环深度 ≤ 1、单循环 ≤ 8 次；`balanced`/`ultra`：源码 ≤ 64 KiB、采样 ≤ 16、循环深度 ≤ 2、单循环 ≤ 32 次）；
  4. Ghostty 模板不要自己写 `#version` 或 `void main()`，直接实现 `void mainImage(out vec4 fragColor, in vec2 fragCoord)`。

参考官方主题的完整实现：[themes/nerv-eva/shaders/live.glsl](../themes/nerv-eva/shaders/live.glsl)、[themes/nerv-eva/shaders/live.hlsl](../themes/nerv-eva/shaders/live.hlsl) 与 [themes/kyoto-sakura/shaders/live.glsl](../themes/kyoto-sakura/shaders/live.glsl)。

---

## 7. 版权、来源证明与字体规则

1. **必填 `LICENSE` 与 `CREDITS.md`**：所有主题包都必须包含清晰的许可证和素材署名；`manifest.json` 需填写 `provenance`（`wallpaperOrigin`: `original` | `cc0` | `cc-by` | `licensed` | `none`，`shaderOrigin`: `original` | `mit-adapted` | `none`）。
2. **禁止侵权素材**：严禁在主题包中打包未经授权的商用插画、动漫截图或无明确许可的第三方壁纸。
3. **严禁在主题包中塞入字体文件**：`.ttf` / `.otf` / `.woff2` 不在主题包允许扩展名之列。请在 `tokens.json` 的 `typography.families` 中引用 Font Catalog ID（或字面字体名 + 目录兜底），**用户执行 `kiseki theme install` 时会自动并行补齐缺失的目录字体，开箱即用**：
   - **核心 4 套**（随安装器默认预装）：`jetbrains-mono-nf`、`maple-mono-nf-cn`、`departure-mono-nf`、`fusion-pixel-12-zh`
   - **社区高频按需 12 套**：`fira-code-nf`、`caskaydia-cove-nf`、`hack-nf`、`meslo-lg-nf`、`iosevka-nf`、`victor-mono-nf`、`geist-mono-nf`、`monaspace-neon-nf`、`ubuntu-mono-nf`、`commit-mono-nf`、`lxgw-wenkai-mono`、`sarasa-term-sc`
   - **收录其他开源字体**：如果你的主题使用了上述列表之外的开源字体（允许 `OFL-1.1` / `MIT` / `Apache-2.0` / `UFL-1.0` / `BSD-3-Clause`），只需在向 `nerv-base/kiseki-themes` 提交主题 PR 时，**在同一个 PR 中顺便新增 `data/fonts/<font-id>.yml`**；CI 门禁会自动校验许可证、裁剪精简字重包并发布至远程 `fonts/catalog.json`，合并后无需等待 CLI 发版即可自动下载生效。

---

## 8. 调试与发布前验证清单

在分享你的主题包之前，建议完整跑一遍以下检查：

```bash
# 1. 全量静态校验（输出 JSON 便于查看具体对比度与 Shader 预算）
kiseki theme validate ./my-theme --json

# 2. 本地安装并测试 5 档渲染配置
kiseki theme install ./my-theme --force
kiseki use my-theme --profile balanced
kiseki profile eco
kiseki profile ultra
kiseki profile static
kiseki profile accessibility

# 3. 若为 Agent / Universal 主题，测试透底与实心两种模式
kiseki use my-theme --target agent --surface transparent
kiseki agent surface solid

# 4. 混搭测试（确认你的 L1/L3 层可以被其他主题干净组合）
kiseki compose --palette my-theme --atmosphere starlight-8bit
kiseki compose --reset

# 5. 运行全链路诊断
kiseki doctor
```
