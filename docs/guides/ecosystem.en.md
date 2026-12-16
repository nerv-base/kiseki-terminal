# 05 · Ecosystem & Nix / Dotfiles Guide

[简体中文](./ecosystem.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/ecosystem)

Kiseki v2 **never silently modifies your editor, multiplexer, or Git configs**. Every theme switch deterministically compiles all Tier 2 artifacts under `<kiseki_config>/generated/`, and only writes drop-in theme files when you explicitly opt in via `--only` or `enabledAdapters`.

---

## 1. Tier 2 Ecosystem Adapters & Activation

| Tool | Adapter ID | Generated Artifact (`generated/`) | Opt-In Host Target | Activation |
| :--- | :--- | :--- | :--- | :--- |
| **Neovim** | `neovim` | `nvim/kiseki.lua` | `~/.config/nvim/colors/kiseki.lua` (Windows: `%LOCALAPPDATA%\nvim\colors\kiseki.lua`) | `vim.cmd.colorscheme('kiseki')` or `dofile('.../generated/nvim/kiseki.lua')` |
| **Vim** | `vim` | `vim/kiseki.vim` | `~/.vim/colors/kiseki.vim` on Unix, `~/vimfiles/colors/kiseki.vim` on native Windows | Run `:colorscheme kiseki` |
| **Helix** | `helix` | `helix/kiseki.toml` | `~/.config/helix/themes/kiseki.toml` (sends `SIGUSR1` to `hx` on Unix) | Set `theme = "kiseki"` in `helix/config.toml` |
| **tmux** | `tmux` | `tmux.conf` | Marker `source-file` block in `~/.tmux.conf` or `~/.config/tmux/tmux.conf` (Unix/WSL) | Mounted on opt-in, or manual `source-file ".../generated/tmux.conf"` |
| **Zellij** | `zellij` | `zellij.kdl` | `~/.config/zellij/themes/kiseki.kdl` | Set `theme "kiseki"` in `~/.config/zellij/config.kdl` |
| **bat** | `bat` | `bat/Kiseki.tmTheme` | `~/.config/bat/themes/Kiseki.tmTheme` (honors `$BAT_CONFIG_DIR`, runs `bat cache --build`) | Export `BAT_THEME=Kiseki` |
| **git-delta** | `delta` | `delta.gitconfig` | **Pure artifact — never edits `~/.gitconfig`** | `[include]` from `~/.gitconfig` (see below) |
| **lazygit** | `lazygit` | `lazygit.yml` | **Pure artifact — never edits `config.yml`** | Append via `LG_CONFIG_FILE` (see below) |
| **btop** | `btop` | `btop/kiseki.theme` | `~/.config/btop/themes/kiseki.theme` | Set `color_theme = "kiseki"` in `~/.config/btop/btop.conf` |
| **fzf / eza** | Synced via shell hook | `env.{zsh,bash,fish,ps1}` | Automatically exports `FZF_DEFAULT_OPTS` and `EZA_COLORS` | Works out of the box with zero extra setup |

---

## 2. Opting In via CLI or `config.toml`

### One-off CLI Opt-In

```bash
kiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop
```

### Persistent Allow-List (`config.toml`)

To sync specific Tier 1 + Tier 2 adapters on every switch without passing `--only`:

```toml
# ~/.config/kiseki/config.toml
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

> When `enabledAdapters` is omitted, all installed Tier 1 hosts auto-sync while Tier 2 stays compiled under `generated/` without touching host tool folders.

---

## 3. Zero-Touch Dotfiles Snippets (Read `generated/` Directly)

You can source artifacts straight from `generated/` in your dotfiles so theme switches take effect immediately without host writes:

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

`kiseki use nerv-eva --only lazygit` prints a command for the generated file in your installation. With the default Kiseki directory, use this in zsh or bash.

```bash
export LG_CONFIG_FILE="${LG_CONFIG_FILE:-$(lazygit --print-config-dir)/config.yml},$HOME/.config/kiseki/generated/lazygit.yml"
```

In Windows PowerShell or PowerShell 7, use the following command.

```powershell
$env:LG_CONFIG_FILE = $(if ($env:LG_CONFIG_FILE) { $env:LG_CONFIG_FILE } else { Join-Path (lazygit --print-config-dir) 'config.yml' }) + ",$HOME/.config/kiseki/generated/lazygit.yml"
```

### tmux (`~/.tmux.conf`)
```tmux
if-shell "[ -f ~/.config/kiseki/generated/tmux.conf ]" "source-file ~/.config/kiseki/generated/tmux.conf"
```

### Starship (`~/.config/starship.toml`)
Use `promptPolicy = "palette-only"`, include the `[palettes.kiseki]` table from `generated/starship-palette.toml`, and set `palette = "kiseki"`.

---

## 4. Nix / Home Manager & Read-Only Dotfiles

For setups managed by **Nix / Home Manager / chezmoi / GNU Stow** (including read-only `/nix/store` symlinks):

1. **Symlink preservation**: Kiseki never replaces a symlink with a regular file.
2. **Automatic read-only fallback**: read-only host configs cleanly downgrade to `render-only` with copy-paste include hints.
3. **Explicit pure-artifact mode**: emit `generated/` files without touching any host config:

```bash
kiseki init --render-only
kiseki use kyoto-sakura --render-only
```

Or persist globally in `~/.config/kiseki/config.toml`:

```toml
renderOnly = true
```

### Home Manager Example (Ghostty + Zsh)

Point Home Manager at the stable `generated/` paths once—subsequent `kiseki use <id> --render-only` switches take effect immediately without running `home-manager switch`:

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

### Complete `generated/` Artifact Layout

| Category | Relative Paths under `<kiseki_config>/generated/` |
| :--- | :--- |
| **Terminals** | `ghostty.conf` · `kitty.conf` · `wezterm.lua` · `iterm2-dynamic-profile.json` · `alacritty.toml` · `apple-terminal.json` · `wt-visual.json` |
| **Shaders** | `shaders/active.glsl` · `shaders/active.hlsl` |
| **Shell / Prompt / Card** | `env.zsh` · `env.bash` · `env.fish` · `env.ps1` · `prompt.omp.json` · `prompt.omp.palette.json` · `starship-palette.toml` · `fastfetch.jsonc` |
| **Tier 2 Tools** | `nvim/kiseki.lua` · `vim/kiseki.vim` · `helix/kiseki.toml` · `tmux.conf` · `zellij.kdl` · `bat/Kiseki.tmTheme` · `delta.gitconfig` · `lazygit.yml` · `btop/kiseki.theme` |
| **Coding Agents** | `agents/opencode.json` (plus compat `opencode.json`) · `agents/claude-code.json` · `agents/codex.tmTheme` · `agents/pi.json` · `agents/gemini-cli.json` · `agents/qwen-code.json` · `agents/qoder.json` · `agents/crush.json` · `agents/kimi.json` · `agents/minimax-code.json` · `agents/stepcode.json` |
| **Side-by-Side Profiles** | `agents/wt-profile.json` · `agents/iterm2-profile.json` · `agents/wezterm.lua` · `agents/kitty.conf` |
