# 02 · Terminals & Shells Guide

[简体中文](./terminals.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/terminals)

Kiseki v2 deterministically compiles semantic tokens for **7 major terminal emulators**, **4 shells**, and **Oh My Posh / Starship / Fastfetch**. This guide summarizes exact per-terminal capability parity, mounting strategies, live reload behavior, and platform specifics.

---

## 1. 7-Terminal Capability Parity Matrix

Derived directly from the engine's authoritative parity contract ([crates/kiseki-compiler/src/parity.rs](../../crates/kiseki-compiler/src/parity.rs)):

| Terminal | Palette / ANSI 16 | Opacity & Blur | Wallpaper | Live Shader | Font / Line-Height / Ligatures | Mount Mechanism | Hot Reload |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- | :--- |
| **Ghostty** | Exact | Opacity + blur radius | Exact (fit & align) | **GLSL** (single-pass postprocess) | Exact (macOS `dpiScale`, default `1.25×`) | External `config-file` | Sends `SIGUSR2` |
| **Windows Terminal** | Exact (`purple` alias) | Opacity + Acrylic + **Mica** | Exact | **HLSL** (layered `t0` text + `t1` wallpaper) | Font + cellHeight (preserves user features) | Comment-preserving JSONC leaf patch | Native file watcher |
| **Kitty** | Exact | Opacity + blur radius | Adapted (`background_tint = 1 - opacity`) | Degrades to static wallpaper | Exact | External `include` | Sends `SIGUSR1` |
| **WezTerm** | Exact | Opacity, macOS blur radius, Windows Acrylic or Mica | Layered `Color` + `File` | Degrades to static wallpaper | Exact | Marker block with `pcall(dofile)` | Native config watcher |
| **iTerm2** | Exact (sRGB dicts) | Opacity + blur radius | Adapted (`Blend = 1 - opacity`) | Degrades to static wallpaper | Exact (Vertical Spacing + Ligatures) | Dynamic Profile + **Parent Profile** | Dynamic Profile watcher |
| **Alacritty** | Exact | Opacity + blur toggle | Degraded (unsupported upstream) | Degraded (unsupported upstream) | Primary font (no synthetic pixel offset) | TOML `general.import` | Native config watcher |
| **Apple Terminal** | Exact (16 sRGB ANSI colors) | — | Unsupported | Unsupported | Primary font | Updates visual fields in the default profile | When Terminal reloads its preferences |

Running inside Apple Terminal or specifying `--only apple-terminal` applies the theme to the existing default profile. Each window and tab keeps its selected profile. Uninstall restores each value Kiseki still owns and preserves colors or fonts you edited later.

---

## 2. Terminal-Specific Notes

### Ghostty (macOS / Linux)
- Appends an external `config-file` directive pointing to `generated/ghostty.conf`; your keybindings and shell-integration stay untouched.
- Dynamic shaders compile to `generated/shaders/active.glsl`, using `kiseki_bg_mask()` to protect code legibility and `kiseki_narrow_factor()` to fade artwork smoothly in narrow split panes.
- **Unified shader coordinates**: Ghostty uses a top-left origin on macOS (Metal) and a bottom-left origin on Linux (OpenGL); Kiseki automatically injects a coordinate bridge when compiling for Linux so the same `live.glsl` renders identically across macOS, Linux, and Windows Terminal. See the [Community Theme Authoring Guide](../COMMUNITY_THEMES.en.md#6-parameterized-shaders-glsl--hlsl).
- Override target path via `KISEKI_GHOSTTY_CONFIG`.

### Windows Terminal (Windows)
- Uses a lossless `jsonc-parser` CST patch on `settings.json`: **all comments, formatting, custom profiles, and keybindings are preserved intact**.
- Live shaders use **layered HLSL compositing**: `t0` (terminal glyphs) over `t1` (wallpaper + effects) via Source-Over blending so effects never muddy code. Static tiers (`static` / `accessibility`) fall back to native `backgroundImage*`.
- Supports 4K scaling, Mica material, and an optional side-by-side `Kiseki Agent` profile (see [03 · Coding Agent Themes Guide](./coding-agents.en.md)).
- When Stable and Preview coexist, Kiseki uses the active session’s settings directory or Windows Terminal package identity. If the channel is ambiguous, it generates the theme and asks you to set `KISEKI_WT_SETTINGS`. Set this variable to a specific `settings.json` to select a channel or portable installation.

### Kitty (macOS / Linux)
- Adds an external `include` pointing to `generated/kitty.conf` and signals running instances via `SIGUSR1`.
- Enabling `kiseki agent profile on` also emits `generated/agents/kitty.conf` for dedicated agent windows.
- Override target path via `KISEKI_KITTY_CONFIG`.

### WezTerm (Cross-Platform)
- Injects a single marker block using `pcall(dofile, ".../generated/wezterm.lua")`, degrading silently if missing so your `wezterm.lua` can never break on startup.
- Renders wallpaper as a layered background stack (`Color` base + `File` artwork) for consistent opacity and alignment across any viewport ratio.
- WezTerm `20230712-072601-f4abf8fd` and later can apply Acrylic on Windows 10/11 when the theme requests blur and window opacity is below `1`. A theme with `useMica` requests Mica, which requires Windows 11 build 22621 or later. Kiseki preserves the theme’s opacity. WezTerm recommends `0` for the clearest Mica effect. [WezTerm backdrop settings](https://wezterm.org/config/lua/config/win32_system_backdrop.html)
- Override target path via `KISEKI_WEZTERM_CONFIG`.

### iTerm2 (macOS)
- Uses **Dynamic Profiles with Parent Profile inheritance**: writes visual attributes to a managed `Kiseki` Dynamic Profile without touching your original profile's keybindings or command settings.
- Override parent profile name via `KISEKI_ITERM2_PARENT_PROFILE` or file path via `KISEKI_ITERM2_DYNAMIC_PROFILE`.

### Alacritty (Cross-Platform)
- Imports `generated/alacritty.toml` through `general.import`, syncing colors, cursor style, window opacity, padding, and primary font.
- Override target path via `KISEKI_ALACRITTY_CONFIG`.

---

## 3. Zero-Fork Shell Hooks & Multi-Window Sync

Kiseki installs a single clean marker block for **Zsh**, **Bash**, **Fish**, and **PowerShell 5.1 / 7**:

- The shell checks the theme generation in `state.gen` with built-ins. While Agent sessions are active, Zsh checks their PIDs with a built-in and Fish on macOS runs one `ps` per prompt for all sessions. A stale session triggers `kiseki agent leave --prune`.
- **Automatic cross-window sync**: running `kiseki use <id>` in Window A increments `state.gen`; every other open shell updates Oh My Posh colors, command syntax highlighting (`zsh-syntax-highlighting` / `fish_color_*` / `PSReadLine`), and `FZF_DEFAULT_OPTS` / `EZA_COLORS` on its next prompt.
- **Windows PowerShell dual-profile support**: discovers both Windows PowerShell 5.1 and PowerShell 7 profiles, including OneDrive Known Folder Move redirected `Documents` directories, and clears Mark of the Web (`Zone.Identifier`) after writing profiles and `generated\env.ps1`. If Windows PowerShell 5.1 is still `Restricted`, set `CurrentUser` with `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`; if locked by Group Policy, launch per-process with `powershell.exe -ExecutionPolicy Bypass` (or `pwsh.exe -ExecutionPolicy Bypass` — **do NOT add `-NoProfile`**).
- **Zero behavior hijacking**: never overrides `ls`, `cat`, `grep`, `cd`, `zoxide`, or Vim/Emacs keybindings.

```bash
# Inspect generated zero-fork sync hooks
kiseki shell-init zsh
kiseki shell-init bash
kiseki shell-init fish
kiseki shell-init pwsh

# Generate shell completions (bash / zsh / fish / powershell / elvish)
kiseki completions zsh > ~/.zfunc/_kiseki
```

---

## 4. Prompt & Fastfetch Protection Policy

`promptPolicy` in `config.toml` controls prompt integration:

| Policy | Behavior |
| :--- | :--- |
| `managed-template` (default) | Emits a zero-command declarative `generated/prompt.omp.json` (6 built-in presets: `tactical-bar`, `shrine-ribbon`, `cinematic-line`, `pixel-frame`, `bubble-pill`, `minimal`) hot-reloaded by the shell hook |
| `palette-only` | **Leaves your prompt layout untouched**, emitting `generated/prompt.omp.palette.json` and `generated/starship-palette.toml` for you to reference |
| `disabled` | Emits no prompt artifacts and never touches prompt configuration |

- Quickly adjust prompt integration anytime via `kiseki compose --prompt palette-only` or `kiseki compose --prompt none`.
- Set `KISEKI_NO_FETCH=1` to suppress automatic Fastfetch banners in specific sessions, or run `kiseki fetch` on demand.

---

## 5. SSH & Remote Sessions

When running over SSH (`SSH_CONNECTION` / `SSH_TTY`), Kiseki automatically suppresses local desktop terminal config writes and reload signals while still updating shell palettes and `generated/` artifacts safely.
