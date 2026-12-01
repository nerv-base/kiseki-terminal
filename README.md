<p align="center">
  <img src="./assets/hero-v2.png" alt="Kiseki Terminal v2 — Universal Anime Terminal Theming Engine" width="100%" />
</p>

<p align="center">
  <a href="https://kisekiterm.dev"><img src="https://img.shields.io/badge/Docs-kisekiterm.dev-66f0ff?style=flat-square" alt="Website" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-ff82b8?style=flat-square" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/Engine-Rust_Single_Binary-f06a22?style=flat-square" alt="Rust Engine" />
  <img src="https://img.shields.io/badge/Shaders-GLSL_%2F_HLSL_naga_Validated-b48efe?style=flat-square" alt="naga Validated Shaders" />
  <img src="https://img.shields.io/badge/WCAG_2.1-Verified-3fe08a?style=flat-square" alt="WCAG Verified" />
</p>

<p align="center">
  <strong>简体中文</strong> · <a href="./README.en.md">English</a>
</p>

> **Kiseki Terminal v2** — 面向终端生态的统一视觉与沉浸式主题引擎（Rust 单二进制，零运行时脚本依赖）。  
> 5 层语义设计 Token · 按层混搭（`compose`）· 参数化 GLSL/HLSL 动态 Shader（内置 `naga` 校验）· 非侵入式事务挂载与一键回滚 · 中英双语 CLI/TUI 与社区主题市场。

---

## 核心特性（v2 架构）

- **单二进制离线开箱即用**：内置全部 4 套官方主题包（壁纸 / TrueColor Logo / GLSL+HLSL Shader / 5 层 Token），无需 Python 或外部运行时。
- **零侵入挂载 & 事务可回滚**：宿主配置仅通过外部 `include` / 标记块 / 无损 JSONC 叶子补丁 / Parent Profile 继承挂载，每次变更写入事务日志，支持 `kiseki rollback` 一键还原与 `kiseki recover --safe` 紧急逃生。
- **绝不劫持终端行为**：只接管视觉层（配色 / 字体 / 壁纸 / Shader / Prompt / Fastfetch / 命令行语法高亮色板），绝不篡改 `ls`/`cat`/`cd` 别名、键位绑定或用户 Shell 行为；提供 `--render-only` 纯产物模式适配 Nix / Home Manager / Dotfiles。
- **零 fork 热同步**：Zsh / Bash / Fish / PowerShell 用内建命令比较 `state.gen`。有活跃 Agent 会话时，macOS Fish 还会在每次提示符刷新时调用一次 `ps`。切换主题后终端（Ghostty `SIGUSR2` / Kitty `SIGUSR1` / WT·WezTerm·iTerm2·Alacritty 自动监听）、Oh My Posh Prompt、Fastfetch 与命令语法高亮即时联动。
- **强安全社区主题包**：纯声明式 JSON + `naga` Shader 静态编译与 TDR 复杂度预算 + WCAG 2.1 对比度门禁 + 白名单扩展名 / 拒绝符号链接与任何可执行脚本；内置 `kiseki theme init` 一键生成过检脚手架，并支持 `kiseki theme import` 一键导入外部 Claude Code / OpenCode / `.tmTheme` 主题。
- **Coding Agent 双槽位主题体系**：面向终端与 Coding Agent TUI（Claude Code、OpenCode、Codex CLI、Pi、Gemini CLI、Charm Crush、Antigravity CLI `agy`）提供独立双槽位状态、空格多选目标、透底合成（`surfaceMode` 保留终端壁纸与动态 Shader）与可选同屏 `Kiseki Agent` 终端 Profile。
- **原生中英双语体验（`zh` / `en`）**：安装脚本、CLI、TUI 与 `--help` 自动探测系统语言，随时可通过 `--lang zh|en|auto`、`KISEKI_LANG` 或 `config.toml` 切换；社区市场支持双语简介与跨语言搜索。

---

## 支持宿主与生态矩阵

| 层级 | 类别 | 支持目标 | 集成机制 |
| :--- | :--- | :--- | :--- |
| **Tier 1（自动挂载）** | 终端模拟器 | **Ghostty** · **Windows Terminal** · **Kitty** · **WezTerm** · **iTerm2** · **Alacritty** · **Apple Terminal**（按需） | 外部 `include` / JSONC 保留注释补丁 / `pcall(dofile)` / Parent Profile 继承（Apple Terminal 仅在当前会话或 `--only` 时同步） |
| **Tier 1（自动挂载）** | Shell | **Zsh** · **Bash** · **Fish** · **PowerShell 5.1 / 7** | 单块标记锚点 + 零 fork `state.gen` 热同步钩子 |
| **Tier 1（自动生成）** | Prompt & 信息卡 | **Oh My Posh** · **Starship**（配色片段） · **Fastfetch** | 零命令段声明式配置（6 套内置预设），检测到用户自建 Prompt 时显式保护 |
| **Coding Agents（双槽位多选）** | Coding Agent TUI | **Claude Code** · **OpenCode** · **Codex CLI**（`.tmTheme`） · **Pi Coding Agent** · **Gemini CLI**（无损 JSONC 补丁） · **Charm Crush** · **Antigravity CLI (`agy`)**（终端色板透传） | 自动探测 + Ratatui 空格多选持久化 `agentTargets`，原生 Drop-in 主题与透底合成，可选同屏 `Kiseki Agent` 终端 Profile |
| **Tier 2（编译产物 + `--only` Opt-In）** | 编辑器 / 复用器 / 工具 | **Neovim** · **Vim** · **Helix** · **tmux** · **Zellij** · **bat**（原生 `.tmTheme`） · **git-delta** · **lazygit** · **btop**（外加 **fzf** / **eza** 环境变量） | 每次切主题自动输出到 `generated/`；传 `--only <id>` 或配置 `enabledAdapters` 时才写入宿主 `themes/`/`colors/` 或 `tmux.conf` |

---

## 官方主题一览

| 主题 ID | 名称 | 风格 | Prompt 预设 |
| :--- | :--- | :--- | :--- |
| `nerv-eva` | **NERV UNIT-02** | 特務機関 NERV 弐号機 · 战术蓝图暗红橙 · MAGI 扫描线 + AT-Field 六边形 | `tactical-bar` |
| `kyoto-sakura` | **Kyoto Sakura** | 夜樱绘卷 · 和风月夜神社 · 垂枝樱瓣 + 萤火虫 + 灯笼摇曳 + 镜池微澜 | `shrine-ribbon` |
| `shinkai-rain` | **Shinkai Rain** | 言叶之雨 · 新海诚东京雨夜 · 视差雨丝 + 积水涟漪 + 暖金散景 | `cinematic-line` |
| `starlight-8bit` | **Starlight 8-Bit** | 星屑 8-Bit · 复古像素夜空 · 像素星海闪烁 + 定时流星 | `pixel-frame` |

![NERV UNIT-02 Preview](./previews/nerv-eva.png)
![Kyoto Sakura Preview](./previews/kyoto-sakura.png)
![Shinkai Rain Preview](./previews/shinkai-rain.png)
![Starlight 8-Bit Preview](./previews/starlight-8bit.png)

---

## 安装与快速开始

### 独立安装脚本（推荐）

各平台脚本都校验 SHA-256，默认安装同一 stable 渠道正式版（可通过 `KISEKI_CHANNEL=beta` 跟随测试版），并并行安装 Oh My Posh、Fastfetch、`bat`、`fzf`、`zoxide` 与四族核心字体（`env.*` 会将私有 `vendor/bin` 追加到 `PATH` 末尾，系统已装版本优先，绝不注入别名或 `zoxide init`）。

```bash
# macOS / Linux（自动探测系统语言；可用 --lang zh|en 或 KISEKI_LANG=zh|en 指定）
curl -fsSL https://kisekiterm.dev/install.sh | sh
"$HOME/.local/bin/kiseki" init
```

```powershell
# Windows PowerShell（自动探测系统语言；可用 $env:KISEKI_LANG='zh'|'en' 或 -Lang 指定）
irm https://kisekiterm.dev/install.ps1 | iex
kiseki init
```

macOS / Linux 如使用自定义安装目录，可复制脚本最后打印的可执行文件路径，在当前终端启动向导。新开的 Zsh、Bash 和 Fish 终端会从启动文件加载更新后的 PATH。

### 通过包管理器安装

Homebrew 安装 tap 中的 CLI 版本与全部外部工具（Oh My Posh、Fastfetch、`eza`、`bat`、`fzf`、`zoxide` 与两个 Zsh 插件）。tap 通常随正式版更新，可能晚于独立脚本。安装后请用同一版 CLI 为当前用户补齐四族核心字体。

```bash
brew install nerv-base/tap/kiseki
kiseki deps install --only-fonts
kiseki init
```

```bash
# Cargo Binstall（Rust）
cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli
kiseki deps install
```

### 从源码构建（需要 Rust 1.90+）

```bash
git clone -b v2 https://github.com/nerv-base/kiseki-terminal.git
cd kiseki-terminal
cargo build --release -p kiseki-cli

# 软链到 PATH（例如 ~/.local/bin）
mkdir -p ~/.local/bin
ln -sf "$PWD/target/release/kiseki" ~/.local/bin/kiseki

# 一键初始化向导（自动探测环境、兼容 v1 迁移并安全挂载）
"$HOME/.local/bin/kiseki" deps install
"$HOME/.local/bin/kiseki" init
```

> 独立脚本可传 `--skip-fonts` / `-SkipFonts` 跳过字体下载。应用社区主题时，CLI 还可自动补齐主题声明的目录字体。[快速开始与字体目录](./docs/guides/quickstart.md#3-依赖工具与-16-开源字体目录)。

---

## 常用命令

| 命令 | 说明 |
| :--- | :--- |
| `kiseki --lang <auto\|zh\|en>` | 全局指定或覆盖 CLI / TUI / `--help` 显示语言（全局选项还包括 `--json` / `--quiet` / `--render-only` / `--dry-run`） |
| `kiseki init` | 交互式初始化向导（支持 `--non-interactive` / `--aliases` / `--render-only`） |
| `kiseki pick [--terminal\|--agent]` | 方向键交互式主题选择器（支持分类过滤与按 `Tab` 逛社区市场，回车一键安装热切） |
| `kiseki use <id>` | 切换主题并按分类路由到终端或 Agent 槽位（支持 `--target terminal\|agent\|all`、`--select`、`--surface`、`--profile`、`--only <adapters>`） |
| `kiseki agent targets\|surface\|follow\|profile` | 管理 Coding Agent 槽位：空格多选目标 Agent、切换透底/实心模式（`auto\|transparent\|solid`）、恢复跟随终端、开关同屏 `Kiseki Agent` 终端 Profile |
| `kiseki compose` | 按层混搭多个主题（`--palette` / `--syntax` / `--atmosphere` / `--typography` / `--overrides` / `--prompt` / `--reset`） |
| `kiseki profile [tier]` | 查看支持档位或切换渲染档位：`static` / `eco` / `balanced` / `ultra` / `accessibility` |
| `kiseki live [on\|off\|toggle]` | 快速开关动态 Shader（主题默认动态档 ↔ `static`） |
| `kiseki bg <0..1\|off\|reset>` | 调整壁纸透明度、关闭或恢复主题默认 |
| `kiseki font [style] [size]` | 覆盖终端字体栈、字号或锁定字体不被主题覆盖（`--lock` / `--unlock`） |
| `kiseki status` | 查看终端槽位与 Coding Agent 槽位、环境、适配器、产物与依赖摘要（支持 `--json`） |
| `kiseki deps [install]` | 查看主题能力、工具来源与版本，或并行下载安装全部外部工具与核心字体（支持 `--json`） |
| `kiseki fonts status\|list\|install` | 检查字体状态、浏览 16+ 开源字体目录，或并行按需安装字体（`theme \| all \| <font-id>`） |
| `kiseki update [check\|channel\|mute\|unmute]` | 检查并自更新 Kiseki 主程序，切换 `stable` / `beta` 更新渠道或关闭自动提醒 |
| `kiseki doctor [--fix]` | 全链路诊断（路径权限、字体、依赖、Shader、Agent 与宿主配置验证；加 `--fix` 自动清理过期锁与残余预览） |
| `kiseki rollback [tx-id\|--list]` | 列出或回滚到上一次 / 指定历史事务快照 |
| `kiseki recover --safe [--rollback]` | 安全逃生：强制静态模式、关闭 Shader、损坏自动修复 |
| `kiseki gallery search\|info\|refresh\|sources` | 搜索社区市场（支持 `--sort`、`--category`、`--tuned-for`、`--shader`、`--wallpaper`、`--dark`、`--light`）与索引源 |
| `kiseki theme init\|import\|list\|info\|validate\|install\|update\|remove` | 脚手架生成、外部单 Agent 主题导入（`claude-code`/`opencode`/`tmtheme`）、校验、安装及更新主题包 |
| `kiseki shell-init <zsh\|bash\|fish\|pwsh>` | 输出零 fork Shell 初始化同步脚本 |
| `kiseki completions <shell>` | 输出 Bash / Zsh / Fish / PowerShell / Elvish 自动补全脚本 |
| `kiseki fetch` | 使用当前主题配置展示 Fastfetch 系统信息卡 |
| `kiseki migrate [--apply]` | 探测并可逆迁移 Kiseki v1 旧版安装 |
| `kiseki uninstall [--purge]` | 干净撤销所有宿主挂载（加 `--purge` 清除本地数据） |

---

## 文档与使用指南（Guides）

在线交互版文档同步托管于 **[kisekiterm.dev/#docs](https://kisekiterm.dev/#docs)**，仓库内提供完整中英双语 Markdown 指南（[docs/guides/README.md](./docs/guides/README.md)）：

- **01 · 快速开始与安装**：[docs/guides/quickstart.md](./docs/guides/quickstart.md)（安装渠道、国内外镜像、并行依赖/字体与 `kiseki init`）
- **02 · 终端与 Shell 适配指南**：[docs/guides/terminals.md](./docs/guides/terminals.md)（7 大终端能力矩阵、热重载机制、PowerShell/Zsh/Fish/Bash）
- **03 · Coding Agent 主题指南**：[docs/guides/coding-agents.md](./docs/guides/coding-agents.md)（7 大 Agent 原生适配、双槽位、透底合成、`Kiseki Agent` Profile 与 `theme import`）
- **04 · 混搭、Shader 与字体定制**：[docs/guides/customization.md](./docs/guides/customization.md)（L1–L5 语义层、`compose`、5 档渲染、壁纸安全区与字体锁定）
- **05 · 生态工具与 Nix / Dotfiles 集成**：[docs/guides/ecosystem.md](./docs/guides/ecosystem.md)（Neovim/Vim/Helix/tmux/Zellij/bat/delta/lazygit/btop 接入与 `--render-only`）
- **06 · CLI、配置与环境变量参考**：[docs/guides/reference.md](./docs/guides/reference.md)（完整命令速查、`config.toml` 全字段、路径布局与环境变量）
- **07 · 社区主题包与 Shader 开发指南**：[docs/COMMUNITY_THEMES.md](./docs/COMMUNITY_THEMES.md)（Terminal / Agent / Universal 主题开发、`naga` 门禁与 Gallery 投稿）
- **08 · 故障排查、v1 迁移与 FAQ**：[docs/guides/troubleshooting.md](./docs/guides/troubleshooting.md)（`doctor --fix`、`rollback`、`recover --safe`、v1 迁移与常见问题）

## 贡献与工程规范

- **外部贡献指南**：[CONTRIBUTING.md](./CONTRIBUTING.md)（开发环境、13-Crate 架构、如何新增终端/工具适配器与 PR 清单）
- **架构 RFC**：[docs/rfc/README.md](./docs/rfc/README.md) · [0001](./docs/rfc/0001-architecture-and-workspace.md) · [0002](./docs/rfc/0002-theme-schema-and-tokens.md) · [0003](./docs/rfc/0003-adapter-contract-and-capabilities.md) · [0004](./docs/rfc/0004-shader-pipeline-and-security.md) · [0005](./docs/rfc/0005-dependency-and-asset-policy.md) · [0006](./docs/rfc/0006-community-theme-gallery.md) · [0007](./docs/rfc/0007-coding-agent-themes.md)
- **JSON Schemas**：[schemas/manifest.v1.schema.json](./schemas/manifest.v1.schema.json) · [schemas/tokens.v1.schema.json](./schemas/tokens.v1.schema.json)

---

## License

MIT © Kiseki Terminal Contributors · [https://kisekiterm.dev](https://kisekiterm.dev)
