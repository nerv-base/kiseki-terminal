# 02 · 终端与 Shell 适配指南

**简体中文** · [English](./terminals.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/terminals)

Kiseki v2 将全部语义 Token 确定性地编译到 **7 款主流终端模拟器**、**4 款主流 Shell** 以及 **Oh My Posh / Starship / Fastfetch**。本章汇总各终端的真实能力覆盖矩阵、挂载机制、热重载方式及平台差异说明。

---

## 1. 7 大终端能力覆盖矩阵

下表直接对应引擎内权威覆盖契约（[crates/kiseki-compiler/src/parity.rs](../../crates/kiseki-compiler/src/parity.rs)）：

| 终端 | 配色 / ANSI 16 | 窗口透明 & 模糊 | 静态壁纸 | 动态 Shader | 字体 / 行高 / 连字 | 挂载机制 | 热重载方式 |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- | :--- |
| **Ghostty** | 完整 | 透明 + 模糊半径 | 完整（fit & align） | **GLSL**（单通道后处理） | 完整（macOS `dpiScale` 默认 `1.25×`） | 外部 `config-file` | 自动发 `SIGUSR2` |
| **Windows Terminal** | 完整（映射 `purple`） | 透明 + Acrylic + **Mica** | 完整 | **HLSL**（`t0` 文字 + `t1` 壁纸分层） | 字体 + 行高（保留用户 features） | 无损保留注释 JSONC 局部补丁 | 原生监听 `settings.json` 自动刷新 |
| **Kitty** | 完整 | 透明 + 模糊半径 | 适配（`background_tint = 1 - opacity`） | 降级为静态壁纸 | 完整 | 外部 `include` | 自动发 `SIGUSR1` |
| **WezTerm** | 完整 | 透明度、macOS 模糊半径、Windows Acrylic 或 Mica | 分层 `Color` + `File` | 降级为静态壁纸 | 完整 | `pcall(dofile)` 标记块 | 原生监听配置自动刷新 |
| **iTerm2** | 完整（sRGB 字典） | 透明 + 模糊半径 | 适配（`Blend = 1 - opacity`） | 降级为静态壁纸 | 完整（Vertical Spacing + Ligatures） | Dynamic Profile + **Parent Profile 继承** | 监听 Dynamic Profile 自动刷新 |
| **Alacritty** | 完整 | 透明 + 模糊开关 | 不支持（原生限制） | 不支持（原生限制） | 字体（行高不伪造像素偏移） | TOML `general.import` | 原生监听配置自动刷新 |
| **Apple Terminal** | 完整（sRGB ANSI 16 色） | — | 不支持 | 不支持 | 主字体 | 原位更新默认 Profile 的视觉字段 | Terminal 重新载入偏好设置时生效 |

在 Apple Terminal 内运行，或显式指定 `--only apple-terminal`，会为已有默认 Profile 应用主题。每个窗口与标签继续使用原先选择的 Profile。卸载时，Kiseki 逐项还原自己写入的值，并保留你随后修改的颜色或字体。

---

## 2. 各终端使用要点

### Ghostty（macOS / Linux）
- Kiseki 会在你的 Ghostty 配置中追加一行指向 `generated/ghostty.conf` 的外部 `config-file`，绝不改写你的键位或 Shell 集成。
- 动态 Shader 使用编译后的 `generated/shaders/active.glsl`，通过 `kiseki_bg_mask()` 保护左侧代码区清晰度、通过 `kiseki_narrow_factor()` 在窄分屏下平滑淡出立绘。
- **跨平台 Shader 坐标统一**：Ghostty 在 macOS（Metal）使用左上角原点、在 Linux（OpenGL）使用左下角原点；Kiseki 编译期会自动为 Linux 注入坐标桥接层，因此同一份 `live.glsl` 在 macOS / Linux / Windows Terminal 下方向完全一致。详见 [社区主题开发指南](../COMMUNITY_THEMES.md#6-参数化-shader-开发指南glsl--hlsl)。
- 可通过环境变量 `KISEKI_GHOSTTY_CONFIG` 覆盖配置文件路径。

### Windows Terminal（Windows）
- 使用 `jsonc-parser` CST 无损修改 `settings.json`：**完整保留你的注释、缩进、自定义 Profile 和键位**，只更新 Kiseki 管理的配色方案、背景图片/Shader 与外观叶子字段。
- 动态 Shader 采用 **分层 HLSL 渲染**：`t0` 为终端文字、`t1` 为壁纸，通过 Source-Over 合成让特效严格垫在文字底层；静态档位（`static` / `accessibility`）则回落至原生 `backgroundImage*`。
- 支持高分屏 4K 渲染、Mica 材质与可选的独立 `Kiseki Agent` Profile（详见 [03 · Coding Agent 主题指南](./coding-agents.md)）。
- Stable 与 Preview 并存时，Kiseki 优先使用当前会话的配置目录或 Windows Terminal 包标识。若无法识别渠道，CLI 只生成主题文件并提示设置 `KISEKI_WT_SETTINGS`。此变量可直接指定目标 `settings.json`，也适用于绿色版。

### Kitty（macOS / Linux）
- 在 `kitty.conf` 挂载 `include` 引入 `generated/kitty.conf`，切换时通过 `SIGUSR1` 通知运行中的 Kitty 热重载。
- 若同时使用 `kiseki agent profile on`，会额外生成 `generated/agents/kitty.conf` 供独立会话加载。
- 支持环境变量 `KISEKI_KITTY_CONFIG`。

### WezTerm（跨平台）
- 在 `wezterm.lua` 中仅注入一个由标记注释包裹的 `pcall(dofile, ".../generated/wezterm.lua")` 片段，加载失败时静默跳过，绝不弄坏你的 WezTerm 启动。
- 背景采用原生分层数组（底层 `Color` + 顶层 `File` 壁纸），在任意窗口尺寸下都保持准确的 Cover/Contain 对齐与透明度。
- WezTerm 从 `20230712-072601-f4abf8fd` 起支持 Windows 背景材质。主题开启模糊且窗口透明度小于 `1` 时，Windows 10/11 可使用 Acrylic。主题指定 `useMica` 时使用 Mica，需要 Windows 11 build 22621 或更高版本。Kiseki 会保留主题透明度。WezTerm 建议设为 `0` 以充分显示 Mica。[WezTerm 背景材质文档](https://wezterm.org/config/lua/config/win32_system_backdrop.html)
- 支持环境变量 `KISEKI_WEZTERM_CONFIG`。

### iTerm2（macOS）
- 使用 **Dynamic Profiles + Parent Profile 继承**：将视觉配置写入独立的 `Kiseki` Dynamic Profile，不直接改写你的原始 Profile 键位与命令设置。
- 可通过 `KISEKI_ITERM2_PARENT_PROFILE` 指定要继承的父 Profile 名称（默认为当前默认 Profile），或通过 `KISEKI_ITERM2_DYNAMIC_PROFILE` 指定输出路径。

### Alacritty（跨平台）
- 通过 `general.import` 引入 `generated/alacritty.toml`，无损同步配色、光标样式、窗口透明度、内边距与主字体。
- 支持环境变量 `KISEKI_ALACRITTY_CONFIG`。

---

## 3. Shell 零 Fork 热同步与多窗口联动

Kiseki 为 **Zsh**、**Bash**、**Fish** 与 **PowerShell 5.1 / 7** 提供统一的零侵入标记块，只调用 `kiseki shell-init <shell>`（或直接 source 生成的 `env.*`）：

- Shell 用内建命令读取 `state.gen` 并比较主题版本。存在 Agent 会话时，Zsh 用内建命令检查 PID，macOS 上的 Fish 每次刷新提示符时调用一次 `ps` 检查所有会话。检测到失效会话才调用 `kiseki agent leave --prune`。
- **多窗口自动同步**：当你在窗口 A 执行 `kiseki use <id>` 后，`state.gen` 自增，其余所有已打开的窗口在下次敲回车时自动刷新 Oh My Posh 配色、命令行语法高亮（`zsh-syntax-highlighting` / `fish_color_*` / `PSReadLine`）以及 `FZF_DEFAULT_OPTS` / `EZA_COLORS`。
- **Windows PowerShell 双 Profile 兼容**：自动识别 Windows PowerShell 5.1 与 PowerShell 7 的 Profile 路径，并正确处理 OneDrive 重定向后的 `Documents` / `文档` 目录。写入 Profile 与 `generated\env.ps1` 后会自动清除网络标记（`Zone.Identifier`）。若 Windows PowerShell 5.1 执行策略仍为 `Restricted`，可按提示为当前用户设置 `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`；若受组策略锁定，可改用进程级命令 `powershell.exe -ExecutionPolicy Bypass`（或 `pwsh.exe -ExecutionPolicy Bypass`，**不要加 `-NoProfile`**）。
- **绝不篡改命令别名与键位**：不会覆盖 `ls`、`cat`、`grep`、`cd`、`zoxide` 或任何 Vim/Emacs 键位绑定。

### 手动查看或调试 Shell 钩子

```bash
# 查看各 Shell 生成的同步脚本
kiseki shell-init zsh
kiseki shell-init bash
kiseki shell-init fish
kiseki shell-init pwsh

# 生成自动补全脚本（支持 bash / zsh / fish / powershell / elvish）
kiseki completions zsh > ~/.zfunc/_kiseki
```

---

## 4. Prompt 与 Fastfetch 保护策略

`config.toml` 中的 `promptPolicy` 决定 Kiseki 如何与 Prompt 引擎协作：

| 策略值 | 行为说明 |
| :--- | :--- |
| `managed-template`（默认） | 生成零命令段、纯声明式的 `generated/prompt.omp.json`（支持 `tactical-bar` / `shrine-ribbon` / `cinematic-line` / `pixel-frame` / `bubble-pill` / `minimal` 6 套预设）并由 Shell 钩子热加载 |
| `palette-only` | **不改动你的 Prompt 布局**，仅输出 `generated/prompt.omp.palette.json` 与 `generated/starship-palette.toml` 供你在自己的配置里引用 |
| `disabled` | 完全不输出也不干预任何 Prompt 配置 |

- 切换到 `kiseki compose --prompt palette-only` 或 `kiseki compose --prompt none` 也可随时快速调整 Prompt 策略。
- 若希望抑制某些会话自动运行 Fastfetch，可设置环境变量 `KISEKI_NO_FETCH=1`；随时运行 `kiseki fetch` 手动展示当前主题的 Fastfetch 系统卡片。

---

## 5. SSH 与远程会话行为

Kiseki 会自动检测 SSH 会话（`SSH_CONNECTION` / `SSH_TTY` 等环境信号），在远程会话中自动抑制对本机桌面终端配置文件的写入与重载信号，避免误改配置，同时保留 Shell 配色与 `generated/` 编译产物。
