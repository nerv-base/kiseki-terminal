# 01 · Quickstart & Installation

[简体中文](./quickstart.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/quickstart)

**Kiseki Terminal v2** is a single-binary Rust theming engine with zero runtime script dependencies. All 4 official anime theme packs (`nerv-eva`, `kyoto-sakura`, `shinkai-rain`, `starlight-8bit`) ship embedded offline, including palettes, wallpapers, parameterized GLSL/HLSL shaders, prompts, Fastfetch cards, and multi-tool compilers.

---

## 1. Choose an Install Channel

### Option 1: Standalone One-Line Installer (Recommended, Stable & Beta)

The macOS/Linux and Windows scripts verify SHA-256 checksums and provision the selected release’s tools and four core font families. Both default to the stable channel; set `KISEKI_CHANNEL=beta` to follow prereleases or `KISEKI_VERSION` to pin a tag.

```bash
# macOS / Linux
curl -fsSL https://kisekiterm.dev/install.sh | sh
"$HOME/.local/bin/kiseki" init

# Override language or skip core font downloads
curl -fsSL https://kisekiterm.dev/install.sh | sh -s -- --lang en --skip-fonts
```

```powershell
# Windows PowerShell 5.1 / 7+
irm https://kisekiterm.dev/install.ps1 | iex
kiseki init

# Explicit language or mirror override
$env:KISEKI_LANG='en'; $env:KISEKI_MIRROR='global'; irm https://kisekiterm.dev/install.ps1 | iex
```

> **Windows PowerShell Execution Policy note**: Windows PowerShell 5.1 defaults to `Restricted`. While `irm ... | iex` completes installation in memory, new windows will not load `$PROFILE` or `generated\env.ps1`. The installer, `kiseki init`, and `kiseki doctor` inspect both `powershell.exe` and `pwsh.exe` and only run `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser` (no admin required) with your explicit consent. If Group Policy locks execution policy, use a per-process launch instead: `powershell.exe -ExecutionPolicy Bypass` (or `pwsh.exe -ExecutionPolicy Bypass` — **do NOT add `-NoProfile`**). See [08 · Troubleshooting](./troubleshooting.en.md).

The Unix installer runs in a child shell. Its printed `init` command uses the installed executable’s full path and works immediately, including with `--install-dir`. It saves the PATH configuration in your Zsh, Bash or Fish startup files. Each new terminal adds the directory only when it is missing from PATH. If the installer reports a read-only file or another shell, add the directory to that shell’s PATH manually.

### Option 2: Homebrew (macOS / Linux)

```bash
brew install nerv-base/tap/kiseki
kiseki deps install --only-fonts
```

The tap normally updates on stable releases and can lag behind the scripts. Homebrew installs Oh My Posh, Fastfetch, `eza`, `bat`, `fzf`, `zoxide`, `zsh-syntax-highlighting` and `zsh-autosuggestions`. The second command installs JetBrains Mono Nerd Font, Departure Mono, Maple Mono and Fusion Pixel from the CLI version’s dependency manifest.

### Option 3: Cargo Binstall or Source Build

```bash
# Cargo Binstall (does not auto-install external tools or fonts)
cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli

# Or build from source (requires Rust 1.90+)
git clone -b v2 https://github.com/nerv-base/kiseki-terminal.git
cd kiseki-terminal
cargo build --release -p kiseki-cli
```

> After installing via Cargo Binstall or source, run `kiseki deps install` to fetch Oh My Posh, Fastfetch, `bat`, `fzf`, `zoxide`, and core fonts in parallel.

---

## 2. Run the Interactive Setup Wizard

In a terminal with Kiseki on PATH, run the command below. For the shell that launched the Unix installer, use the full-path command above.

```bash
kiseki init
```

The wizard safely sets up your environment without ever hijacking existing behavior:

1. **Auto-detects hosts**: scans all 7 supported terminals (Ghostty, Windows Terminal, Kitty, WezTerm, iTerm2, Alacritty, Apple Terminal) and 4 shells (Zsh, Bash, Fish, PowerShell 5.1 & 7).
2. **Protects existing prompts**: if an Oh My Posh or Starship config is already present, Kiseki explicitly asks whether to manage the template (`managed-template`), emit palette tokens only (`palette-only`), or leave prompts untouched (`disabled`).
3. **Detects Kiseki v1**: offers a reversible, backup-first migration when a legacy v1 install is found.
4. **Non-invasive mounts**: appends external `include` directives, a single marker block, lossless comment-preserving JSONC patches, or iTerm2 Parent Profile inheritance. Read-only dotfiles (e.g., Nix / Home Manager) downgrade automatically to `render-only`.

Non-interactive / scripted modes:

```bash
# Script-friendly setup (safe defaults; never overwrites an existing prompt)
kiseki init --non-interactive

# Compile artifacts under generated/ without editing any host config
kiseki init --render-only

# Opt in to legacy `theme` / `themes` shell aliases
kiseki init --aliases
```

---

## 3. Parallel Dependencies & 16+ Open-Source Font Catalog

The standalone installers use a two-stage pipeline: Stage 1 verifies and installs `kiseki`, and Stage 2 invokes `kiseki deps install` with **8 concurrent workers, 8 MiB multi-Range chunking, automatic resume, and pure-Rust ZIP / tar.gz extraction**. Verified Oh My Posh, Fastfetch, `bat`, `fzf`, and `zoxide` binaries live in Kiseki's private `vendor/bin`, which `env.*` appends to the tail of `PATH` (system binaries on `PATH` always take precedence, and Kiseki never injects aliases or `zoxide init`). `eza` remains package-manager-only because upstream does not publish prebuilt binaries for every supported platform.

```bash
# Inspect external tool sources, versions & capabilities
kiseki deps

# Provision tools and all 4 trimmed core font families (or filter)
kiseki deps install
kiseki deps install --only-tools
kiseki deps install --only-fonts

# Inspect fonts, browse the 16+ catalog, or install selectively
kiseki fonts status
kiseki fonts list
kiseki fonts install theme           # fonts needed by active theme
kiseki fonts install all             # all 4 core font families
kiseki fonts install fira-code-nf    # specific catalog font ID
```

- **4 Core Trimmed Families**: `jetbrains-mono-nf`, `maple-mono-nf-cn`, `departure-mono-nf`, `fusion-pixel-12-zh` (CDN packs are trimmed to faces used by Kiseki + OFL licenses, with idempotent receipts to skip already-installed fonts).
- **14 Community On-Demand Families**: `fira-code-nf`, `caskaydia-cove-nf`, `hack-nf`, `meslo-lg-nf`, `iosevka-nf`, `victor-mono-nf`, `geist-mono-nf`, `monaspace-neon-nf`, `ubuntu-mono-nf`, `commit-mono-nf`, `lxgw-wenkai-mono`, `sarasa-term-sc`, `maple-mono-cn`, `openmono-nerd` (plus dynamic extensions from remote `fonts/catalog.json`).
- **Auto-Font Install for Community Themes**: running `kiseki theme install <id>` (or installing from the TUI Gallery) automatically downloads any missing catalog fonts declared by the theme (opt out with `--no-fonts` or `KISEKI_AUTO_FONTS=0`).
- **Install Paths & Platform Notes**: fonts install to `~/Library/Fonts` (macOS), `~/.local/share/fonts/kiseki` (Linux), and `%LOCALAPPDATA%\Microsoft\Windows\Fonts` (Windows). Kiseki also ships vendored Zsh plugins under `vendor/share/zsh` as a fallback when system plugins are absent. Upstream Fastfetch does not currently publish a Linux musl ARM64 binary; an existing system binary continues to work.

---

## 4. First Theme Switch & Daily Commands

```bash
# Interactive TUI picker (↑/↓ live preview, Esc zero-side-effect cancel, Tab for Gallery)
kiseki pick

# Or switch directly to an official theme
kiseki use nerv-eva
kiseki use kyoto-sakura
kiseki use shinkai-rain
kiseki use starlight-8bit

# Inspect terminal & agent slots, adapters, and artifacts
kiseki status

# Render themed Fastfetch system card
kiseki fetch

# Self-update or switch between stable / beta release channels
kiseki update check
kiseki update channel beta
kiseki update
```

### Next Steps

- Check terminal capability parity & live-reload behavior → [02 · Terminals & Shells Guide](./terminals.en.md)
- Configure independent themes for Claude Code, OpenCode, Codex, Gemini CLI & more → [03 · Coding Agent Themes Guide](./coding-agents.en.md)
- Mix layers, adjust shaders, and lock fonts → [04 · Compose, Shaders & Fonts](./customization.en.md)
