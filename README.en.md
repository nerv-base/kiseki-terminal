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
- **Zero-Fork Live Sync**: Zsh / Bash / Fish / PowerShell hooks read a single `state.gen` integer on the hot path with zero subshell spawns. Switching themes immediately syncs your terminal (Ghostty `SIGUSR2` / Kitty `SIGUSR1` / Windows Terminal, WezTerm, iTerm2 & Alacritty live reload), Oh My Posh prompt, Fastfetch, and command syntax colors.
- **Sandboxed Community Theme Packs**: Strictly declarative JSON + embedded `naga` shader compilation & TDR complexity budgets + WCAG 2.1 contrast gates + strict file extension whitelist (no symlinks or executable scripts). Includes `kiseki theme init` to scaffold a validation-clean starter pack in seconds.
- **Native Bilingual Support (`zh` / `en`)**: Auto-detects system locale across the installers, CLI, TUI, and `--help` output, with explicit overrides via `--lang zh|en|auto`, `KISEKI_LANG`, or `config.toml`, plus bilingual descriptions & cross-language search across Kiseki Gallery.

---

## Supported Hosts & Ecosystem Matrix

| Tier | Category | Targets | Integration Mechanism |
| :--- | :--- | :--- | :--- |
| **Tier 1 (Auto-Mounted)** | Terminal Emulators | **Ghostty** · **Windows Terminal** · **Kitty** · **WezTerm** · **iTerm2** · **Alacritty** · **Apple Terminal** (on-demand) | External `include` / comment-preserving JSONC patch / `pcall(dofile)` / Parent Profile inheritance (Apple Terminal syncs only when active or via `--only`) |
| **Tier 1 (Auto-Mounted)** | Shells | **Zsh** · **Bash** · **Fish** · **PowerShell 5.1 / 7** | Single marker block + zero-fork `state.gen` hot-sync hook |
| **Tier 1 (Auto-Generated)** | Prompt & Info Card | **Oh My Posh** · **Starship** (palette snippet) · **Fastfetch** | Zero-command declarative templates with explicit protection for existing user prompts |
| **Tier 2 (Compiled Artifacts + `--only` Opt-In)** | Editors / Multiplexers / CLI Tools | **Neovim** · **Vim** · **Helix** · **tmux** · **Zellij** · **OpenCode** · **bat** (native `.tmTheme`) · **git-delta** · **lazygit** · **btop** (plus **fzf** / **eza** env palettes) | Always compiled to `generated/`; mounted into host `themes/`/`colors/` or `tmux.conf` only when `--only <id>` or `enabledAdapters` is configured |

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

### Package Managers (Available on Stable Release)

```bash
# Homebrew (macOS / Linux, pushed to Tap on v2.0.0 stable release)
brew install nerv-base/tap/kiseki

# Cargo Binstall (Rust)
cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli
```

### Standalone One-Line Installers (SHA-256 Verified, Bilingual Auto-Detect & Override)

Both installers auto-detect your system language (prompting interactively only if no `zh`/`en` locale is detected) and pass your chosen language into Stage 2 dependency installation. Override anytime with `--lang en|zh` / `-Lang en|zh` or `KISEKI_LANG`.

```bash
# macOS / Linux
curl -fsSL https://kisekiterm.dev/install.sh | sh

# Explicit language example
curl -fsSL https://kisekiterm.dev/install.sh | KISEKI_LANG=en sh
```

```powershell
# Windows PowerShell 5.1+ / 7+
irm https://kisekiterm.dev/install.ps1 | iex

# Explicit language example
$env:KISEKI_LANG='en'; irm https://kisekiterm.dev/install.ps1 | iex
```

### Build from Source (Requires Rust 1.85+)

```bash
git clone -b v2 https://github.com/nerv-base/kiseki-terminal.git
cd kiseki-terminal
cargo build --release -p kiseki-cli

# Symlink into PATH (e.g. ~/.local/bin)
mkdir -p ~/.local/bin
ln -sf "$PWD/target/release/kiseki" ~/.local/bin/kiseki

# Launch interactive setup wizard (auto-detects hosts, migrates v1 & mounts safely)
kiseki init
```

### Dependencies & Recommended Fonts

Homebrew installs Oh My Posh, Fastfetch, Zsh syntax highlighting, and Zsh autosuggestions automatically. The standalone installers use a **two-stage parallel architecture**: Stage 1 verifies and installs `kiseki`, and Stage 2 delegates to the native Rust downloader (`kiseki deps install`) with **8 concurrent workers, 8 MiB multi-Range chunking for large assets, live multi-line progress bars, automatic Range resume, and pure-Rust ZIP extraction** (no external `unzip` required). Verified Oh My Posh and Fastfetch binaries are installed into Kiseki's private `vendor/bin` (system tools on `PATH` always take precedence). Kiseki also writes vendored Zsh plugins used as a fallback if system plugins are absent.

`cargo binstall` and source builds do not auto-install external dependencies or fonts—run `kiseki deps install` anytime to provision them, or `kiseki deps` to inspect capabilities and versions. Upstream Fastfetch does not currently publish a Linux musl ARM64 binary; an existing system binary continues to work.

By default, the installer provisions **4 core open-source font families** (JetBrains Mono NF, Departure Mono NF, Maple Mono NF CN, and Fusion Pixel 12px) using **trimmed CDN font packs** (only the faces used by Kiseki + OFL licenses) with idempotent receipts so reruns skip already-installed fonts. Opt out with `| sh -s -- --skip-fonts` (Unix) or `-SkipFonts` (PowerShell). The catalog also includes **12 popular community open-source fonts** (FiraCode NF, CaskaydiaCove NF, Hack NF, MesloLGS NF, Iosevka NF, VictorMono NF, GeistMono NF, MonaspiceNe NF, UbuntuMono NF, CommitMono NF, LXGW WenKai Mono, and Sarasa Term SC) and merges remote `fonts/catalog.json` dynamically: **`kiseki theme install` (and the TUI Gallery) automatically downloads any missing catalog fonts required by a community theme out of the box** (pass `--no-fonts` to skip). Run `kiseki fonts status`, `kiseki fonts list`, or `kiseki fonts install [theme|all|<font-id>]` anytime.

---

## Common Commands

| Command | Description |
| :--- | :--- |
| `kiseki --lang <auto\|zh\|en>` | Override CLI / TUI / `--help` display language globally (also via `KISEKI_LANG` or `config.toml`) |
| `kiseki init` | Interactive setup wizard (`--non-interactive` / `--render-only`) |
| `kiseki pick` | Interactive TUI theme picker (press `Tab` to lazily browse & install from Kiseki Gallery) |
| `kiseki use <id>` | Switch active theme (`nerv-eva`, `kyoto-sakura`, `shinkai-rain`, `starlight-8bit`, or community theme; `--only <adapters>` for Tier 2 opt-in) |
| `kiseki compose` | Mix layers across themes (`--palette` / `--syntax` / `--atmosphere` / `--typography` / `--overrides` / `--prompt` / `--reset`) |
| `kiseki profile <tier>` | Switch render tier: `static` / `eco` / `balanced` / `ultra` / `accessibility` |
| `kiseki live [on\|off]` | Quickly toggle live shaders (`balanced` ↔ `static`) |
| `kiseki bg <0..1\|off\|reset>` | Adjust wallpaper opacity, disable wallpaper, or reset to theme default |
| `kiseki font` | Override terminal font stack/size or lock fonts (`--lock` / `--unlock`) |
| `kiseki status` | Inspect active theme, environment, adapters, artifacts & deps summary (`--json`) |
| `kiseki deps [install]` | Inspect tool sources, versions & remedies, or install tools and core fonts in parallel (`--json`) |
| `kiseki fonts status\|list\|install` | Check font status, browse the 16+ open-source font catalog, or install fonts in parallel (`theme \| all \| <font-id>`) |
| `kiseki update [check\|channel]` | Self-update Kiseki or switch between `stable` and `beta` release channels |
| `kiseki doctor` | Full diagnostics (path permissions, fonts, deps, naga shaders & host config validation) |
| `kiseki rollback [tx-id]` | Roll back to the previous or a specific transaction snapshot |
| `kiseki recover --safe` | Safe escape: force static mode, disable shaders & repair damaged state |
| `kiseki gallery search\|info\|refresh\|sources` | Browse & search Kiseki Gallery (`--sort trending\|downloads\|stars\|updated\|newest`, bilingual descriptions & search) |
| `kiseki theme init\|list\|info\|validate\|install\|update\|remove` | Scaffold, validate, install (local / archive / Gallery short ID / `github:owner/repo`), and update theme packs |
| `kiseki shell-init <zsh\|bash\|fish\|pwsh>` | Emit zero-fork shell sync initialization hook |
| `kiseki completions <shell>` | Generate Bash / Zsh / Fish / PowerShell / Elvish completion scripts |
| `kiseki fetch` | Render themed Fastfetch system info card |
| `kiseki migrate [--apply]` | Detect and reversibly migrate legacy Kiseki v1 installations |
| `kiseki uninstall [--purge]` | Cleanly detach all host mounts (`--purge` deletes local config, themes & journals) |

---

## Contributing & Community Themes

- **Contributor Guide**: [CONTRIBUTING.en.md](./CONTRIBUTING.en.md) ([中文版](./CONTRIBUTING.md)) — dev environment, 13-crate architecture, adding terminal/tool adapters & PR checklist
- **Community Theme Authoring Guide**: [docs/COMMUNITY_THEMES.en.md](./docs/COMMUNITY_THEMES.en.md) ([中文版](./docs/COMMUNITY_THEMES.md)) — `kiseki theme init` scaffolding, 5-layer tokens, parameterized shaders, bilingual `subtitleI18n` / Gallery `description.{en,zh}` & security/licensing rules
- **Architecture RFCs**: [docs/rfc/README.md](./docs/rfc/README.md)
- **JSON Schemas**: [schemas/manifest.v1.schema.json](./schemas/manifest.v1.schema.json) · [schemas/tokens.v1.schema.json](./schemas/tokens.v1.schema.json)

---

## License

MIT © Kiseki Terminal Contributors · [https://kisekiterm.dev](https://kisekiterm.dev)
