# 05 · 生态工具与 Nix / Dotfiles 集成指南

**简体中文** · [English](./ecosystem.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/ecosystem)

Kiseki v2 坚持**默认绝不擅自改动你的编辑器、复用器或 Git 配置**：每次切换主题时，引擎都会在 `<kiseki_config>/generated/` 下自动编译全部 Tier 2 生态产物，只有当你显式使用 `--only` 或在 `config.toml` 中配置 `enabledAdapters` 时，才会写入对应工具的 drop-in 主题目录。

---

## 1. Tier 2 生态工具一览与启用方式

| 工具 | Adapter ID | 生成产物（`generated/`） | Opt-In 宿主落盘路径 | 在工具中启用方式 |
| :--- | :--- | :--- | :--- | :--- |
| **Neovim** | `neovim` | `nvim/kiseki.lua` | `~/.config/nvim/colors/kiseki.lua`（Windows: `%LOCALAPPDATA%\nvim\colors\kiseki.lua`） | `vim.cmd.colorscheme('kiseki')` 或 `dofile('.../generated/nvim/kiseki.lua')` |
| **Vim** | `vim` | `vim/kiseki.vim` | Unix 为 `~/.vim/colors/kiseki.vim`，原生 Windows 为 `~/vimfiles/colors/kiseki.vim` | 执行 `:colorscheme kiseki` |
| **Helix** | `helix` | `helix/kiseki.toml` | `~/.config/helix/themes/kiseki.toml`（macOS/Linux 自动发 `SIGUSR1` 给 `hx` 热重载） | 在 `helix/config.toml` 设置 `theme = "kiseki"` |
| **tmux** | `tmux` | `tmux.conf` | `~/.tmux.conf` 或 `~/.config/tmux/tmux.conf` 注入 `source-file` 标记块（仅 Unix/WSL） | 自动挂载并支持重载，或手动 `source-file ".../generated/tmux.conf"` |
| **Zellij** | `zellij` | `zellij.kdl` | `~/.config/zellij/themes/kiseki.kdl` | 在 `~/.config/zellij/config.kdl` 设置 `theme "kiseki"` |
| **bat** | `bat` | `bat/Kiseki.tmTheme` | `~/.config/bat/themes/Kiseki.tmTheme`（尊重 `$BAT_CONFIG_DIR`，写入后自动运行 `bat cache --build`） | 导出 `export BAT_THEME=Kiseki` |
| **git-delta** | `delta` | `delta.gitconfig` | **纯产物，永不修改 `~/.gitconfig`** | 在 `~/.gitconfig` 手动 `[include]`（见下） |
| **lazygit** | `lazygit` | `lazygit.yml` | **纯产物，永不修改 `config.yml`** | 通过 `LG_CONFIG_FILE` 引入（见下） |
| **btop** | `btop` | `btop/kiseki.theme` | `~/.config/btop/themes/kiseki.theme` | 在 `~/.config/btop/btop.conf` 设置 `color_theme = "kiseki"` |
| **fzf / eza** | 随 Shell 自动同步 | `env.{zsh,bash,fish,ps1}` | 随零 fork Shell 钩子自动导出 `FZF_DEFAULT_OPTS` 与 `EZA_COLORS` | 无需额外操作，切换主题自动联动 |

---

## 2. 按需启用与持久化配置

### 方式一：单次命令行 Opt-In

```bash
# 仅同步指定 Tier 2 工具
kiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop
```

### 方式二：在 `config.toml` 中持久化启用（推荐）

如果不希望每次切换都写 `--only`，只需在对应工具中直接引用 `generated/` 产物，或在 `config.toml` 的 `enabledAdapters` 白名单中同时列入你想同步的 Tier 1 和 Tier 2 Adapter ID：

```toml
# ~/.config/kiseki/config.toml（设置后仅同步列表内的适配器）
enabledAdapters = [
  "ghostty",
  "zsh",
  "prompt",
  "fastfetch",
  "neovim",
  "helix",
  "tmux",
  "bat",
  "btop",
]
```

> 提示：如果不设置 `enabledAdapters`，所有 Tier 1 宿主（终端/Shell/Prompt/Fastfetch）自动探测并同步，Tier 2 仍保持安全编译到 `generated/`。

---

## 3. 常见工具零侵入引用片段（无需改动宿主目录）

即使完全不使用 `--only`，也可以在各工具自己的 dotfiles 里**直接读取 `generated/` 目录**，每次切主题自动同步：

### Neovim (`init.lua`)
```lua
local kiseki = vim.fn.expand("~/.config/kiseki/generated/nvim/kiseki.lua")
if vim.fn.filereadable(kiseki) == 1 then
  dofile(kiseki)
end
```

### git-delta (`~/.gitconfig`)
```ini
[include]
  path = ~/.config/kiseki/generated/delta.gitconfig
[delta]
  features = kiseki
```

### lazygit

`kiseki use nerv-eva --only lazygit` 会按当前安装位置给出接入命令。使用 Kiseki 默认目录时，zsh 和 bash 可执行下列命令。

```bash
export LG_CONFIG_FILE="${LG_CONFIG_FILE:-$(lazygit --print-config-dir)/config.yml},$HOME/.config/kiseki/generated/lazygit.yml"
```

Windows PowerShell 和 PowerShell 7 可执行下列命令。

```powershell
$env:LG_CONFIG_FILE = $(if ($env:LG_CONFIG_FILE) { $env:LG_CONFIG_FILE } else { Join-Path (lazygit --print-config-dir) 'config.yml' }) + ",$HOME/.config/kiseki/generated/lazygit.yml"
```

### tmux (`~/.tmux.conf`)
```tmux
if-shell "[ -f ~/.config/kiseki/generated/tmux.conf ]" "source-file ~/.config/kiseki/generated/tmux.conf"
```

### Starship (`~/.config/starship.toml`)
配合 `promptPolicy = "palette-only"` 使用，将 `generated/starship-palette.toml` 中的 `[palettes.kiseki]` 合并进你的配置并设置 `palette = "kiseki"`。

---

## 4. Nix / Home Manager / 只读 Dotfiles 工作流

如果你的 dotfiles 由 **Nix / Home Manager / chezmoi / GNU Stow** 管理，或者指向只读符号链接（例如 `/nix/store/...`）：

1. **自动保护 Symlink**：Kiseki 写入任何宿主文件时都会尊重符号链接语义，绝不把你的 symlink 覆盖成普通文件。
2. **只读配置自动降级**：检测到目标配置只读时自动降级为 `render-only` 并给出引用提示，绝不报错中断。
3. **显式纯产物模式**：可通过全局参数或持久化配置让 Kiseki **永不触碰任何宿主配置文件**，只更新 `<kiseki_config>/generated/`：

```bash
# 单次纯编译
kiseki init --render-only
kiseki use kyoto-sakura --render-only
```

或在 `~/.config/kiseki/config.toml` 中永久开启：

```toml
renderOnly = true
```

### Home Manager 示例（Ghostty + Zsh）

在你的 `home.nix` 中直接引用 Kiseki 的稳定产物路径（路径固定，切主题时只需运行 `kiseki use <id> --render-only` 即可热生效，无需重新 `home-manager switch`）：

```nix
{ config, ... }:
let
  kisekiGen = "${config.xdg.configHome}/kiseki/generated";
in {
  programs.ghostty.settings.config-file = "?${kisekiGen}/ghostty.conf";

  programs.zsh.initContent = ''
    if command -v kiseki >/dev/null 2>&1; then
      eval "$(kiseki shell-init zsh)"
    fi
  '';
}
```

### `generated/` 目录完整产物清单

| 分类 | 相对路径（位于 `<kiseki_config>/generated/`） |
| :--- | :--- |
| **终端** | `ghostty.conf` · `kitty.conf` · `wezterm.lua` · `iterm2-dynamic-profile.json` · `alacritty.toml` · `apple-terminal.json` · `wt-visual.json` |
| **Shader** | `shaders/active.glsl` · `shaders/active.hlsl` |
| **Shell / Prompt / 信息卡** | `env.zsh` · `env.bash` · `env.fish` · `env.ps1` · `prompt.omp.json` · `prompt.omp.palette.json` · `starship-palette.toml` · `fastfetch.jsonc` |
| **Tier 2 工具** | `nvim/kiseki.lua` · `vim/kiseki.vim` · `helix/kiseki.toml` · `tmux.conf` · `zellij.kdl` · `bat/Kiseki.tmTheme` · `delta.gitconfig` · `lazygit.yml` · `btop/kiseki.theme` |
| **Coding Agents** | `agents/opencode.json`（兼容保留 `opencode.json`）· `agents/claude-code.json` · `agents/codex.tmTheme` · `agents/pi.json` · `agents/gemini-cli.json` · `agents/qwen-code.json` · `agents/qoder.json` · `agents/crush.json` · `agents/kimi.json` · `agents/minimax-code.json` · `agents/stepcode.json` |
| **同屏 Agent Profile** | `agents/wt-profile.json` · `agents/iterm2-profile.json` · `agents/wezterm.lua` · `agents/kitty.conf` |
