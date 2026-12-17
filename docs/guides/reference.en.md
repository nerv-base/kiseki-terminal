# 06 · CLI, Config & Environment Reference

[简体中文](./reference.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/cli)

Authoritative reference for every **Kiseki Terminal v2** CLI command, `config.toml` option, filesystem root, and environment variable.

---

## 1. Global Flags (Every Subcommand)

| Flag | Description |
| :--- | :--- |
| `--json` | Emit machine-readable JSON output for scripts and CI |
| `-q`, `--quiet` | Suppress non-essential human-readable output |
| `--render-only` | Compile artifacts under `generated/` without modifying any host config |
| `--dry-run` | Preview the transaction plan without writing to disk |
| `--lang <auto\|zh\|en>` | Override CLI / TUI / `--help` language (precedence: `--lang` > `KISEKI_LANG` > `config.toml` > system locale) |

---

## 2. Complete CLI Reference

### Theme Switching & Appearance

| Command | Flags & Behavior |
| :--- | :--- |
| `kiseki init` | Interactive setup wizard (`--non-interactive`, `--aliases` for `theme`/`themes`, `--render-only`) |
| `kiseki pick` | Interactive TUI theme picker (live preview, `Esc` zero-side-effect cancel, `Tab` Gallery); `--terminal` / `--agent` start pre-filtered |
| `kiseki use <id>` | Route by `manifest.category` to Terminal or Agent slot (`--target <terminal\|agent\|all>`, `--select`, `--surface <auto\|transparent\|solid>`, `--profile <tier>`, `--appearance <auto\|dark\|light>`, `--session`, `--only <adapters>`) |
| `kiseki compose` | Mix layers (`--palette`, `--syntax`, `--atmosphere`, `--typography`, `--overrides`, `--prompt <id\|palette-only\|none>`, `--reset`) |
| `kiseki profile [tier]` | Show supported profiles or switch to `static` / `eco` / `balanced` / `ultra` / `accessibility` |
| `kiseki live [on\|off\|toggle]` | Quickly toggle live shaders (or pass a tier name directly) |
| `kiseki bg <0..1\|off\|reset>` | Set wallpaper opacity, turn wallpaper off, or reset to theme default |
| `kiseki font [style] [size]` | Override font stack/size; `--lock` / `--unlock` or `kiseki font reset` |
| `kiseki prompt [status\|list\|toolchains\|enable\|disable\|policy\|reset]` | Configure prompt policy and toolchain segments (Tier 1 languages/runtimes incl. `bun`/`uv`, Tier 2 `nix-shell`, Tier 3 cloud/containers/build/pkg; `toolchains` opens Space multi-select or `--set`, with `@tier3`/`@cloud`/`@infra`/`@build`/`@pkg`/`@all` groups) |
| `kiseki status` | Inspect Terminal & Coding Agent slots, detected hosts, artifacts & deps summary (`--json`) |
| `kiseki fetch` | Render themed Fastfetch system card |

### Coding Agent Commands

| Command | Behavior |
| :--- | :--- |
| `kiseki agent targets [--set <ids\|none>]` | Probe installed agents and open Space multi-select (or `--set` non-interactively / `none` to unhook all) |
| `kiseki agent surface <auto\|transparent\|solid>` | Set Coding Agent canvas transparency mode and re-sync selected agents |
| `kiseki agent follow` | Return the Agent slot to automatically follow the active terminal theme |
| `kiseki agent profile [on\|off\|status]` | Inspect or toggle the side-by-side `Kiseki Agent` terminal profile (WT / iTerm2 / WezTerm / Kitty) |
| `kiseki agent switch [on\|off\|status]` | Inspect or toggle in-place terminal palette auto-switching when launching opted-in Coding Agents |
| `kiseki agent hud [on\|off\|status]` | Inspect or toggle the optional transparent 8-Bit HUD extension for Pi Coding Agent |

### Theme Packs & Kiseki Gallery

| Command | Behavior |
| :--- | :--- |
| `kiseki theme list` | List built-in official and installed community themes |
| `kiseki theme info [id]` | Inspect metadata, declared profiles, visuals & WCAG contrast (`kiseki theme <id> info` also works) |
| `kiseki theme init <id>` | Scaffold a validation-clean pack (`--dir`, `--name`, `--author`, `--appearance`, `--category`, `--tuned-for`, `--with-shader`, `--force`) |
| `kiseki theme import --from <fmt> <path>` | Import `claude-code` / `opencode` / `tmtheme` into a full Kiseki pack with auto WCAG contrast repair (`--id`, `--dir`, `--name`, `--author`, `--category`, `--force`) |
| `kiseki theme validate <path>` | Run whitelist, JSON Schema, embedded `naga` shader & WCAG 2.1 checks |
| `kiseki theme install <target>` | Install from local folder, `.tar.gz`, Gallery short ID, or `github:owner/repo[@ref][#subpath]` (`--force`, `--local`, `--gallery`, `--no-fonts`) |
| `kiseki theme update [id\|--all]` | Check and update one or all Gallery-installed themes |
| `kiseki theme remove <id>` | Remove a community theme pack |
| `kiseki gallery search [query]` | Search Gallery (`--sort <trending\|downloads\|stars\|updated\|newest>`, `--dark`, `--light`, `--category`, `--tuned-for`, `--shader`, `--wallpaper`, `--tag`, `--refresh`) |
| `kiseki gallery info <id> [--refresh]` | Show Gallery metadata, capabilities, download/star metrics & release notes |
| `kiseki gallery refresh` / `sources` | Bypass cache to refresh index / list active index sources |

### Dependencies, Fonts, Maintenance & Recovery

| Command | Behavior |
| :--- | :--- |
| `kiseki deps [install]` | Inspect tools & capabilities; `install` provisions tools & core fonts in parallel (`--skip-fonts`, `--only-fonts`, `--only-tools`, `--font <id>`, `--concurrency`, `--mirror`, `--force`) |
| `kiseki fonts status\|list\|install` | Inspect installed fonts, browse 16+ catalog (`--refresh`), install in parallel (`theme` / `all` / `<font-id>`) |
| `kiseki update [check\|channel\|mute\|unmute]` | Self-update (`--check`, `--channel`, `--prerelease`, `--version`, `--with-fonts`, `--skip-deps`, `--force`), switch persistent channel, or mute/unmute notices |
| `kiseki doctor [--fix]` | Run end-to-end diagnostics (`--fix` removes stale locks & crashed previews) |
| `kiseki rollback [tx-id\|--list]` | List recorded transactions or roll back to the previous / specific snapshot |
| `kiseki recover --safe [--rollback]` | Safe escape: force `static` profile, disable shaders & repair damaged state |
| `kiseki shell-init <zsh\|bash\|fish\|pwsh>` | Emit zero-fork shell sync initialization script |
| `kiseki completions <shell>` | Generate completions for `bash` / `zsh` / `fish` / `powershell` / `elvish` |
| `kiseki migrate [--apply]` | Detect and reversibly migrate legacy Kiseki v1 installs (with read-only backup) |
| `kiseki uninstall [--purge]` | Cleanly detach all host mounts (`--purge` deletes local config, themes & journals) |

---

## 3. `config.toml` Full Schema Reference

Default config path:
- **macOS / Linux**: `$XDG_CONFIG_HOME/kiseki/config.toml` (defaults to `~/.config/kiseki/config.toml`)
- **Windows**: `%USERPROFILE%\.config\kiseki\config.toml`

All keys use `camelCase` and fall back to safe defaults when omitted:

```toml
# Prompt integration: "managed-template" (default) | "palette-only" | "disabled"
promptPolicy = "managed-template"

# Adapter allow-list; omit to auto-detect all Tier 1 hosts
# enabledAdapters = ["ghostty", "zsh", "prompt", "fastfetch", "neovim"]

# Selected Coding Agents (managed via `kiseki agent targets`)
# agentTargets = ["claude-code", "opencode", "codex"]

# Global pure-artifact mode (never modifies host configs; ideal for Nix / Home Manager)
renderOnly = false

# Opt-in legacy `theme` / `themes` shell aliases
shellAliases = false

# Lock font stack against subsequent theme switches
fontLocked = false

# Point-size scale for macOS CoreText vs Windows 96 DPI
dpiScale = 1.25

# Daily update check notice (toggle with `kiseki update mute|unmute`)
autoUpdateCheck = false

# Persistent update channel: "stable" (default) | "beta"
updateChannel = "stable"

# Additional local directories to scan for community theme packs
themeDirs = []

# Transaction write durability: "batch" (default) | "full" | "none"
durability = "batch"

# Display language: "auto" (default) | "zh" | "en"
lang = "auto"

# Dedicated side-by-side `Kiseki Agent` terminal profile (`kiseki agent profile on|off`)
agentTerminalProfile = false

# In-place terminal auto-switch when launching opted-in Coding Agents (`kiseki agent switch on|off`)
agentAutoSwitch = false

# Optional transparent 8-Bit HUD extension for Pi Coding Agent (`kiseki agent hud on|off`)
agentHud = false

# Prompt toolchain overrides (defaults to Tier 1 languages/runtimes + Tier 2 nix-shell; omitted when default)
# [prompt]
# preset = "default"               # "default" (T1+T2) | "all" (T1+T2+T3) | "none"
# enable = ["docker", "kubectl"]   # opt-in Tier 3 toolchains
# disable = ["php"]                # hide default toolchains

[gallery]
# Custom gallery index.json URLs or local paths (empty uses official built-in sources)
sources = []
# Optional proxy prefix prepended to GitHub archive downloads
# githubProxy = "https://your-proxy.example/"
# Local index cache TTL in seconds (default: 900 = 15 minutes)
cacheTtlSecs = 900
```

---

## 4. Filesystem Layout (Three Isolated Roots)

| Root | macOS / Linux Default | Windows Default | Contents |
| :--- | :--- | :--- | :--- |
| **Config** | `~/.config/kiseki` | `%USERPROFILE%\.config\kiseki` | `config.toml`, `state.json`, `state.gen`, `generated/`, `preview/`, `vendor/share/zsh` |
| **Cache** | `~/.cache/kiseki` | `%LOCALAPPDATA%\kiseki\cache` | Font cache `fonts.json`, `font-catalog.json`, Gallery index cache |
| **Data** | `~/.local/share/kiseki` | `%LOCALAPPDATA%\kiseki\data` | `themes/official/`, `themes/community/`, `journal/` transaction snapshots |

> Setting `KISEKI_HOME=/path/to/dir` collapses all three roots into a single portable directory (`cache/` and `data/` nested inside).

---

## 5. Environment Variables

### Core & Network

| Variable | Purpose |
| :--- | :--- |
| `KISEKI_HOME` | Override all Kiseki config/cache/data roots (portable mode / hermetic testing) |
| `KISEKI_LANG` | Override display language: `auto` / `zh` / `en` |
| `KISEKI_MIRROR` | Override download mirror region: `cn` (EdgeOne) or `global` (Cloudflare R2) |
| `KISEKI_DL_BASE` | Custom mirror base URL(s), comma-separated |
| `KISEKI_CHANNEL` | One-shot update channel override: `stable` / `beta` |
| `KISEKI_VERSION` | Target release tag (e.g. `v2.0.0-beta.4`) |
| `KISEKI_REPO` | Custom GitHub fallback repository (`owner/repo`) |
| `KISEKI_GALLERY_SOURCE` | Override Gallery index URL or local JSON path |
| `KISEKI_AUTO_FONTS` | Set to `0` / `false` to disable auto-installing missing catalog fonts during `theme install` |
| `KISEKI_FONT_DIR` | Override font installation directory |
| `KISEKI_INSTALL_DIR` | Override Windows `vendor/bin` root or self-update install path |
| `KISEKI_NO_FETCH` | Set to `1` to suppress automatic Fastfetch runs |
| `KISEKI_NO_UPDATE_CHECK` | Set to `1` to disable automatic update notices |

### Host Config Path Overrides (Advanced)

Useful for portable builds, preview versions, or custom dotfile layouts:
- **Terminals**: `KISEKI_GHOSTTY_CONFIG`, `KISEKI_WT_SETTINGS`, `KISEKI_KITTY_CONFIG`, `KISEKI_WEZTERM_CONFIG`, `KISEKI_ITERM2_DYNAMIC_PROFILE`, `KISEKI_ITERM2_PARENT_PROFILE`, `KISEKI_ALACRITTY_CONFIG`
- **Shells**: `KISEKI_ZSHRC`, `KISEKI_BASHRC`, `KISEKI_FISH_CONFIG`, `KISEKI_PWSH_PROFILE`
- **Tier 2 & Coding Agents**: `KISEKI_NVIM_COLORS_FILE`, `KISEKI_VIM_COLORS_FILE`, `KISEKI_HELIX_THEME_FILE`, `KISEKI_TMUX_CONF`, `KISEKI_ZELLIJ_THEME_FILE`, `KISEKI_BAT_THEME_FILE`, `KISEKI_BTOP_THEME_FILE`, `KISEKI_OPENCODE_THEME_FILE`, `KISEKI_CLAUDE_CODE_THEME_FILE`, `KISEKI_CODEX_THEME_FILE`, `KISEKI_PI_THEME_FILE`, `KISEKI_GEMINI_CLI_SETTINGS`, `KISEKI_CRUSH_THEME_FILE`, `KISEKI_AGY_SETTINGS`
