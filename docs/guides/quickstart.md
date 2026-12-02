# 01 · 快速开始与安装

**简体中文** · [English](./quickstart.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/quickstart)

**Kiseki Terminal v2** 是零运行时脚本依赖的 Rust 单二进制主题引擎，离线内置 4 套官方主题包（`nerv-eva`、`kyoto-sakura`、`shinkai-rain`、`starlight-8bit`），涵盖配色、壁纸、GLSL/HLSL 动态 Shader、Prompt、Fastfetch 与多生态工具编译。

---

## 1. 选择安装渠道

### 方式一：一键安装脚本（推荐，正式版 & Beta 均可用）

macOS / Linux 和 Windows 脚本都校验 SHA-256，并安装所选版本的工具与四族核心字体。默认使用 stable 正式版渠道，可用 `KISEKI_CHANNEL=beta` 跟随测试版，或用 `KISEKI_VERSION` 指定发布标签。

```bash
# macOS / Linux
curl -fsSL https://kisekiterm.dev/install.sh | sh
"$HOME/.local/bin/kiseki" init

# 手动指定语言或跳过字体下载
curl -fsSL https://kisekiterm.dev/install.sh | sh -s -- --lang zh --skip-fonts
```

```powershell
# Windows PowerShell 5.1 / 7+
irm https://kisekiterm.dev/install.ps1 | iex
kiseki init

# 手动指定语言或国内镜像
$env:KISEKI_LANG='zh'; $env:KISEKI_MIRROR='cn'; irm https://kisekiterm.dev/install.ps1 | iex
```

> **Windows PowerShell 执行策略提示**：Windows PowerShell 5.1 默认执行策略为 `Restricted`，虽然 `irm ... | iex` 可完成安装，但新开窗口不会加载 `$PROFILE` 与 `generated\env.ps1`。安装器与 `kiseki init` / `kiseki doctor` 会分别检测 `powershell.exe` 与 `pwsh.exe` 并在你确认后仅修改当前用户策略（`Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`，无需管理员）。若受组策略锁定，可改用进程级启动 `powershell.exe -ExecutionPolicy Bypass`（或 `pwsh.exe -ExecutionPolicy Bypass`，**不要加 `-NoProfile`**）；详见 [08 · 故障排查](./troubleshooting.md)。

Unix 安装器运行在子 Shell 中。当前终端可直接复制安装器输出的完整路径运行 `init`，自定义 `--install-dir` 时也适用。脚本会在 Zsh、Bash 或 Fish 启动文件中保存 PATH 配置，供新终端加载，每个终端只会在缺少该目录时将它加入 PATH。如遇只读文件或其他 Shell，请按输出提示手动添加安装目录。

### 方式二：Homebrew（macOS / Linux）

```bash
brew install nerv-base/tap/kiseki
kiseki deps install --only-fonts
```

tap 通常随正式版更新，可能晚于独立脚本。Homebrew 安装 Oh My Posh、Fastfetch、`eza`、`bat`、`fzf`、`zoxide`、Zsh 语法高亮与自动建议。第二条命令按 CLI 版本的依赖清单安装 JetBrains Mono Nerd Font、Departure Mono、Maple Mono 和 Fusion Pixel。

### 方式三：Cargo Binstall 或源码构建

```bash
# Cargo Binstall（不自动安装外部工具与字体）
cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli

# 或从源码编译（需要 Rust 1.90+）
git clone -b v2 https://github.com/nerv-base/kiseki-terminal.git
cd kiseki-terminal
cargo build --release -p kiseki-cli
```

> 通过 Cargo Binstall 或源码构建后，可运行 `kiseki deps install` 一键并行补齐 Oh My Posh、Fastfetch、`bat`、`fzf`、`zoxide` 与核心开源字体。

---

## 2. 运行交互初始化向导

PATH 已生效的终端可执行以下命令。刚运行 Unix 安装器的终端可使用上文的完整路径。

```bash
kiseki init
```

向导会自动完成以下工作，且**绝不破坏已有配置**：

1. **自动探测宿主环境**：扫描已安装的 7 大终端（Ghostty / Windows Terminal / Kitty / WezTerm / iTerm2 / Alacritty / Apple Terminal）与 4 大 Shell（Zsh / Bash / Fish / PowerShell 5.1 & 7）。
2. **检测并保护既有 Prompt**：若检测到你已配置 Oh My Posh 或 Starship，会显式询问选择「由 Kiseki 托管模板 (`managed-template`) / 仅输出配色片段 (`palette-only`) / 跳过 (`disabled`)」，绝不强行覆盖。
3. **探测旧版 v1 安装**：如果本机存在 Kiseki v1，会引导执行带完整备份的可逆迁移。
4. **安全非侵入挂载**：只追加外部 `include`、单个标记锚点、无损保留注释的 JSONC 叶子补丁或 iTerm2 Parent Profile 继承；遇到只读 dotfiles（如 Nix / Home Manager）自动降级为 `render-only`。

非交互 / 自动化场景：

```bash
# CI 或脚本初始化（安全默认，绝不覆写现有 Prompt）
kiseki init --non-interactive

# 仅在 generated/ 输出产物，不修改任何宿主文件
kiseki init --render-only

# 如习惯旧版 `theme` / `themes` 简写，可显式开启可选别名
kiseki init --aliases
```

---

## 3. 依赖工具与 16+ 开源字体目录

一键安装脚本采用两阶段并行架构：Stage 1 校验安装主程序 `kiseki`，Stage 2 调用原生 Rust 下载器（`kiseki deps install`），默认 **8 路并发 + 8 MiB 多 Range 分片 + 断点续传 + 纯 Rust ZIP / tar.gz 解压**，将 Oh My Posh、Fastfetch、`bat`、`fzf` 与 `zoxide` 安装至私有 `vendor/bin`；`env.*` 会将其追加到 `PATH` 末尾（系统 `PATH` 已有同名工具时永远优先复用系统版本，且绝不注入命令别名或 `zoxide init`）。`eza` 因上游未提供全平台预编译包，仍通过 Homebrew / 系统包管理器安装。

```bash
# 查看工具来源、版本及主题能力摘要
kiseki deps

# 按需补齐全部工具与 4 套核心精简字体（或仅装工具 / 仅装字体）
kiseki deps install
kiseki deps install --only-tools
kiseki deps install --only-fonts

# 检查字体安装状态、浏览 16+ 开源字体目录或单独安装
kiseki fonts status
kiseki fonts list
kiseki fonts install theme           # 仅安装当前主题所需字体
kiseki fonts install all             # 安装全部 4 套核心字体
kiseki fonts install fira-code-nf    # 按目录 ID 单独安装
```

- **默认 4 套核心精简字体**：`jetbrains-mono-nf`、`maple-mono-nf-cn`、`departure-mono-nf`、`fusion-pixel-12-zh`（CDN 镜像已做字重子集瘦身并附带 OFL 许可证，幂等凭证自动跳过重复下载）。
- **14 套社区按需字体**：`fira-code-nf`、`caskaydia-cove-nf`、`hack-nf`、`meslo-lg-nf`、`iosevka-nf`、`victor-mono-nf`、`geist-mono-nf`、`monaspace-neon-nf`、`ubuntu-mono-nf`、`commit-mono-nf`、`lxgw-wenkai-mono`、`sarasa-term-sc`、`maple-mono-cn`、`openmono-nerd`，并支持从远程 `fonts/catalog.json` 动态扩展。
- **社区主题自动补齐字体**：运行 `kiseki theme install <id>`（或在 TUI 市场安装）时，Kiseki 会自动并行下载该主题声明的缺失目录字体（传入 `--no-fonts` 或设置 `KISEKI_AUTO_FONTS=0` 可跳过）。
- **字体安装目录与平台说明**：macOS 为 `~/Library/Fonts`、Linux 为 `~/.local/share/fonts/kiseki`、Windows 为 `%LOCALAPPDATA%\Microsoft\Windows\Fonts`。Zsh 插件在系统缺失时会自动回退到 Kiseki 内置的 `vendor/share/zsh`；Linux musl ARM64 当前无上游 Fastfetch 预编译包，已有的系统版本仍可正常使用。

---

## 4. 首次体验与日常操作

```bash
# 打开交互式 TUI 选择器（↑/↓ 实时预览，Esc 零副作用撤回，Tab 逛社区市场）
kiseki pick

# 或直接切换内置主题
kiseki use nerv-eva
kiseki use kyoto-sakura
kiseki use shinkai-rain
kiseki use starlight-8bit

# 查看当前双槽位状态、适配器与产物
kiseki status

# 展示当前主题配色的 Fastfetch 系统信息卡
kiseki fetch

# 检查并自更新 Kiseki（可切换 stable / beta 渠道）
kiseki update check
kiseki update channel beta
kiseki update
```

### 下一步

- 查看你所用终端的能力与热重载细节 → [02 · 终端与 Shell 适配指南](./terminals.md)
- 给 Claude Code / OpenCode / Codex / Gemini CLI 等配独立主题 → [03 · Coding Agent 主题指南](./coding-agents.md)
- 混搭不同主题的配色、壁纸与动态 Shader → [04 · 混搭、Shader 与字体定制](./customization.md)
