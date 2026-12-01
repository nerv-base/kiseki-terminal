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
  <a href="./README.md">简体中文</a> · <strong>English</strong>
</p>

> **Kiseki Terminal v2** — Universal anime-aesthetic visual & immersive theming engine for your terminal ecosystem (single native Rust binary, zero runtime script dependencies).  
> 5-layer semantic design tokens · per-layer composition (`compose`) · parameterized GLSL/HLSL live shaders (embedded `naga` validation) · non-invasive transactional mounts & one-command rollback · bilingual (`zh` / `en`) CLI, TUI & community theme Gallery.

---

## Key Features (v2 Architecture)

- **Single Binary, Offline Ready**: Ships all 4 official theme packs embedded inside the binary (wallpapers / TrueColor ANSI logos / GLSL+HLSL shaders / 5-layer tokens) with zero Python or scripting runtime required.
- **Non-Invasive Mounts & Atomic Rollback**: Integrates via external `include` directives, single marker blocks, comment-preserving JSONC leaf patches, or Parent Profile inheritance. Every change writes a transaction snapshot so `kiseki rollback` restores cleanly and `kiseki recover --safe` gives instant static-mode escape.
- **Never Hijacks Terminal Behavior**: Manages strictly visual layers (colors, fonts, wallpapers, shaders, prompt appearance, Fastfetch, command syntax highlighting). Never overrides `ls`/`cat`/`cd` aliases, keybindings, or shell behavior; `--render-only` emits pure artifacts for Nix / Home Manager / Dotfiles.
- **Zero-Fork Live Sync**: Zsh, Bash, Fish and PowerShell compare `state.gen` using built-ins. While Agent sessions are active, Fish on macOS also runs one `ps` per prompt. Switching themes immediately syncs your terminal (Ghostty `SIGUSR2` / Kitty `SIGUSR1` / Windows Terminal, WezTerm, iTerm2 & Alacritty live reload), Oh My Posh prompt, Fastfetch, and command syntax colors.
- **Sandboxed Community Theme Packs**: Strictly declarative JSON + embedded `naga` shader compilation & TDR complexity budgets + WCAG 2.1 contrast gates + strict file extension whitelist (no symlinks or executable scripts). Includes `kiseki theme init` to scaffold a validation-clean pack in seconds and `kiseki theme import` to convert existing Claude Code / OpenCode / `.tmTheme` themes.
- **Dual-Slot Coding Agent Themes**: Independent terminal + Coding Agent theme slots across **Claude Code, OpenCode, Codex CLI, Pi, Gemini CLI, Charm Crush, and Antigravity CLI (`agy`)**, with Space multi-select targeting, transparent `surfaceMode` (so terminal wallpapers & shaders shine through), and an optional side-by-side `Kiseki Agent` terminal profile.
- **Native Bilingual Support (`zh` / `en`)**: Auto-detects system locale across the installers, CLI, TUI, and `--help` output, with explicit overrides via `--lang zh|en|auto`, `KISEKI_LANG`, or `config.toml`, plus bilingual descriptions & cross-language search across Kiseki Gallery.

---

## Supported Hosts & Ecosystem Matrix

| Tier | Category | Targets | Integration Mechanism |
| :--- | :--- | :--- | :--- |
| **Tier 1 (Auto-Mounted)** | Terminal Emulators | **Ghostty** · **Windows Terminal** · **Kitty** · **WezTerm** · **iTerm2** · **Alacritty** · **Apple Terminal** (on-demand) | External `include` / comment-preserving JSONC patch / `pcall(dofile)` / Parent Profile inheritance (Apple Terminal syncs only when active or via `--only`) |
| **Tier 1 (Auto-Mounted)** | Shells | **Zsh** · **Bash** · **Fish** · **PowerShell 5.1 / 7** | Single marker block + zero-fork `state.gen` hot-sync hook |
| **Tier 1 (Auto-Generated)** | Prompt & Info Card | **Oh My Posh** · **Starship** (palette snippet) · **Fastfetch** | Zero-command declarative templates (6 presets) with explicit protection for existing user prompts |
| **Coding Agents (Dual-Slot Multi-Select)** | Coding Agent TUIs | **Claude Code** · **OpenCode** · **Codex CLI** (`.tmTheme`) · **Pi Coding Agent** · **Gemini CLI** (lossless JSONC patch) · **Charm Crush** · **Antigravity CLI (`agy`)** (ANSI passthrough) | Auto-detection + Ratatui Space multi-select persisted in `agentTargets`, native drop-in themes & transparent `surfaceMode`, plus optional side-by-side `Kiseki Agent` terminal profile |
| **Tier 2 (Compiled Artifacts + `--only` Opt-In)** | Editors / Multiplexers / CLI Tools | **Neovim** · **Vim** · **Helix** · **tmux** · **Zellij** · **bat** (native `.tmTheme`) · **git-delta** · **lazygit** · **btop** (plus **fzf** / **eza** env palettes) | Always compiled to `generated/`; mounted into host `themes/`/`colors/` or `tmux.conf` only when `--only <id>` or `enabledAdapters` is configured |

---

## Official Themes

| Theme ID | Name | Aesthetic | Prompt Preset |
| :--- | :--- | :--- | :--- |
| `nerv-eva` | **NERV UNIT-02** | NERV UNIT-02 · Tactical crimson-amber HUD & MAGI scanlines + AT-Field hexagons | `tactical-bar` |
| `kyoto-sakura` | **Kyoto Sakura** | Moonlit Kyoto Shrine · Weeping sakura petals, drifting fireflies, swaying lantern & pond ripples | `shrine-ribbon` |
| `shinkai-rain` | **Shinkai Rain** | Tokyo Rainy Night · Cinematic parallax rain streaks, puddle ripples & warm golden bokeh | `cinematic-line` |
| `starlight-8bit` | **Starlight 8-Bit** | Starlight 8-Bit · Retro anime pixel night sky, twinkling starfield & periodic shooting stars | `pixel-frame` |

![NERV UNIT-02 Preview](./previews/nerv-eva.png)
![Kyoto Sakura Preview](./previews/kyoto-sakura.png)
![Shinkai Rain Preview](./previews/shinkai-rain.png)
![Starlight 8-Bit Preview](./previews/starlight-8bit.png)

---

## Installation & Quickstart

### Standalone installers (recommended)

Both installers verify SHA-256 checksums and default to the stable channel (set `KISEKI_CHANNEL=beta` to follow prereleases). Each installs the release’s CLI tools (Oh My Posh, Fastfetch, `bat`, `fzf`, `zoxide` into private `vendor/bin`, appended to the tail of `PATH` by `env.*` with zero alias/keybinding hijacking) and four core font families. Override the detected language with `--lang en|zh` / `-Lang en|zh` or `KISEKI_LANG`.

```bash
# macOS / Linux
curl -fsSL https://kisekiterm.dev/install.sh | sh
"$HOME/.local/bin/kiseki" init
```

```powershell
# Windows PowerShell 5.1+ / 7+
irm https://kisekiterm.dev/install.ps1 | iex
kiseki init
```

Use the printed executable path in the current macOS/Linux shell if you chose a custom install directory. New Zsh, Bash and Fish terminals load the updated PATH from their startup files.

### Package managers

Homebrew installs the tap’s CLI version and external tools (Oh My Posh, Fastfetch, `eza`, `bat`, `fzf`, `zoxide`, and both Zsh plugins). The tap normally updates on stable releases and may lag behind the scripts. Install the matching four font families for your user after installing the formula.

```bash
brew install nerv-base/tap/kiseki
kiseki deps install --only-fonts
kiseki init
```

```bash
# Cargo Binstall (Rust)
cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli
kiseki deps install
```

### Build from Source (Requires Rust 1.90+)

```bash
git clone -b v2 https://github.com/nerv-base/kiseki-terminal.git
cd kiseki-terminal
cargo build --release -p kiseki-cli

# Symlink into PATH (e.g. ~/.local/bin)
mkdir -p ~/.local/bin
ln -sf "$PWD/target/release/kiseki" ~/.local/bin/kiseki

# Launch interactive setup wizard (auto-detects hosts, migrates v1 & mounts safely)
"$HOME/.local/bin/kiseki" deps install
"$HOME/.local/bin/kiseki" init
```

> To skip font downloads in a standalone install, pass `--skip-fonts` / `-SkipFonts`. Community themes can install missing catalog fonts when applied. [Quickstart and font catalog](./docs/guides/quickstart.en.md#3-parallel-dependencies--16-open-source-font-catalog).

---

## Common Commands

| Command | Description |
| :--- | :--- |
| `kiseki --lang <auto\|zh\|en>` | Override CLI / TUI / `--help` language globally (other global flags: `--json`, `--quiet`, `--render-only`, `--dry-run`) |
| `kiseki init` | Interactive setup wizard (`--non-interactive` / `--aliases` / `--render-only`) |
| `kiseki pick [--terminal\|--agent]` | Interactive TUI theme picker with category filters and lazy `Tab` Gallery browser |
| `kiseki use <id>` | Switch theme and route to terminal or Coding Agent slot by category (`--target terminal\|agent\|all`, `--select`, `--surface`, `--profile`, `--only`) |
| `kiseki agent targets\|surface\|follow\|profile` | Manage the Coding Agent slot: Space multi-select targets, `surface` mode (`auto\|transparent\|solid`), `follow` terminal theme, or toggle side-by-side `Kiseki Agent` terminal profile |
| `kiseki compose` | Mix layers across themes (`--palette` / `--syntax` / `--atmosphere` / `--typography` / `--overrides` / `--prompt` / `--reset`) |
| `kiseki profile [tier]` | Inspect supported profiles or switch render tier: `static` / `eco` / `balanced` / `ultra` / `accessibility` |
| `kiseki live [on\|off\|toggle]` | Quickly toggle live shaders (theme default dynamic tier ↔ `static`) |
| `kiseki bg <0..1\|off\|reset>` | Adjust wallpaper opacity, disable wallpaper, or reset to theme default |
| `kiseki font [style] [size]` | Override terminal font stack/size or lock fonts (`--lock` / `--unlock`) |
| `kiseki status` | Inspect terminal & Coding Agent slots, environment, adapters, artifacts & deps summary (`--json`) |
| `kiseki deps [install]` | Inspect tool sources, versions & remedies, or install tools and core fonts in parallel (`--json`) |
| `kiseki fonts status\|list\|install` | Check font status, browse the 16+ open-source font catalog, or install fonts in parallel (`theme \| all \| <font-id>`) |
| `kiseki update [check\|channel\|mute\|unmute]` | Self-update Kiseki, switch between `stable` and `beta` channels, or mute/unmute notices |
| `kiseki doctor [--fix]` | Full diagnostics (paths, fonts, deps, shaders, agents & host configs; `--fix` cleans stale locks/previews) |
| `kiseki rollback [tx-id\|--list]` | List or roll back to the previous or a specific transaction snapshot |
| `kiseki recover --safe [--rollback]` | Safe escape: force static mode, disable shaders & repair damaged state |
| `kiseki gallery search\|info\|refresh\|sources` | Browse & search Kiseki Gallery (`--sort`, `--category`, `--tuned-for`, `--shader`, `--wallpaper`, `--dark`, `--light`) |
| `kiseki theme init\|import\|list\|info\|validate\|install\|update\|remove` | Scaffold, import (`claude-code`/`opencode`/`tmtheme`), validate, install, and update theme packs |
| `kiseki shell-init <zsh\|bash\|fish\|pwsh>` | Emit zero-fork shell sync initialization hook |
| `kiseki completions <shell>` | Generate Bash / Zsh / Fish / PowerShell / Elvish completion scripts |
| `kiseki fetch` | Render themed Fastfetch system info card |
| `kiseki migrate [--apply]` | Detect and reversibly migrate legacy Kiseki v1 installations |
| `kiseki uninstall [--purge]` | Cleanly detach all host mounts (`--purge` deletes local config, themes & journals) |

---

## Documentation & User Guides

Interactive bilingual docs are hosted at **[kisekiterm.dev/#docs](https://kisekiterm.dev/#docs)**, mirrored in full under [docs/guides/README.md](./docs/guides/README.md):

- **01 · Quickstart & Installation**: [docs/guides/quickstart.en.md](./docs/guides/quickstart.en.md) (install channels, mirrors, parallel deps/fonts & `kiseki init`)
- **02 · Terminals & Shells Guide**: [docs/guides/terminals.en.md](./docs/guides/terminals.en.md) (7-terminal capability parity matrix, hot reload & shell hooks)
- **03 · Coding Agent Themes Guide**: [docs/guides/coding-agents.en.md](./docs/guides/coding-agents.en.md) (7 agents, dual slots, transparent `surfaceMode`, `Kiseki Agent` profile & `theme import`)
- **04 · Compose, Shaders & Fonts**: [docs/guides/customization.en.md](./docs/guides/customization.en.md) (L1–L5 layers, `compose`, 5 rendering tiers, Code Safe Zone & font lock)
- **05 · Ecosystem & Nix / Dotfiles**: [docs/guides/ecosystem.en.md](./docs/guides/ecosystem.en.md) (Neovim/Vim/Helix/tmux/Zellij/bat/delta/lazygit/btop opt-in & `--render-only`)
- **06 · CLI, Config & Env Reference**: [docs/guides/reference.en.md](./docs/guides/reference.en.md) (full command flags, `config.toml` keys, paths & environment variables)
- **07 · Community Theme Authoring Guide**: [docs/COMMUNITY_THEMES.en.md](./docs/COMMUNITY_THEMES.en.md) (Terminal / Agent / Universal packs, `naga` gates & Gallery submission)
- **08 · Troubleshooting, v1 Migration & FAQ**: [docs/guides/troubleshooting.en.md](./docs/guides/troubleshooting.en.md) (`doctor --fix`, `rollback`, `recover --safe`, v1 migration & FAQ)

## Contributing & Engineering Specs

- **Contributor Guide**: [CONTRIBUTING.en.md](./CONTRIBUTING.en.md) ([中文版](./CONTRIBUTING.md)) — dev environment, 13-crate architecture, adding adapters & PR checklist
- **Architecture RFCs**: [docs/rfc/README.md](./docs/rfc/README.md)
- **JSON Schemas**: [schemas/manifest.v1.schema.json](./schemas/manifest.v1.schema.json) · [schemas/tokens.v1.schema.json](./schemas/tokens.v1.schema.json)

---

## License

MIT © Kiseki Terminal Contributors · [https://kisekiterm.dev](https://kisekiterm.dev)
