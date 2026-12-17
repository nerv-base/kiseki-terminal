# 04 · Compose, Shaders & Fonts

[简体中文](./customization.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/compose)

Kiseki v2 decouples every theme pack into **5 composable semantic layers**, paired with 5 rendering tiers, wallpaper opacity controls, and lockable font stacks—so you can mix the best parts of multiple themes and reset cleanly anytime.

---

## 1. Unified 5-Layer Architecture (L1–L5)

| Layer | `tokens.json` Keys | `kiseki compose` Flag | Responsibility |
| :--- | :--- | :--- | :--- |
| **L1** | `palette` (required) | `--palette <id>` | 8-step surface ramp, text, accents, semantic colors, cursor/selection & ANSI 16 |
| **L2** | `syntax` / `diff` / `ui` / `markdown` / `agent` | `--syntax <id>` | 19 syntax tokens, diff colors, tab/border chrome, Markdown & Coding Agent semantic slots (derived from L1 in OKLCH when omitted) |
| **L3** | `atmosphere` | `--atmosphere <id>` | Window opacity/blur/Mica, wallpaper path/alignment/`codeSafeZone` & GLSL/HLSL live shaders |
| **L4** | `typography` | `--typography <id>` | Font stack (Font Catalog IDs), point size, line-height & ligatures |
| **L5** | `overrides` | `--overrides <id>` | Cursor shape, 6 prompt presets, fzf/eza glyphs, Fastfetch title/labels & per-agent pure-color overrides |

### Layer Composition Examples

```bash
# Combine Kyoto Sakura's palette & syntax with Starlight 8-Bit's meteor shader & wallpaper
kiseki compose --palette kyoto-sakura --syntax kyoto-sakura --atmosphere starlight-8bit

# Keep current palette/atmosphere while borrowing NERV UNIT-02 typography & prompt chrome
kiseki compose --typography nerv-eva --overrides nerv-eva

# Override prompt integration independently
kiseki compose --prompt shinkai-rain
kiseki compose --prompt palette-only
kiseki compose --prompt none

# Reset back to the pure active theme
kiseki compose --reset
```

---

## 2. 5 Rendering Profiles & Live Shaders

Every shader-enabled theme ships a single parameterized template compiled via compile-time macros (and validated by embedded `naga` + TDR budgets):

| Tier | Behavior | Best For |
| :--- | :--- | :--- |
| `balanced` (default) | Full atmosphere with `kiseki_bg_mask()` code protection & narrow-split fade | Everyday plugged-in coding |
| `eco` | Reduced particle/sample density with lower GPU usage | Laptop battery life |
| `ultra` | Maximum visual fidelity and sample count | High-refresh displays & demos |
| `static` | Disables live shaders while keeping palette, fonts & static wallpaper | Minimal GPU load or static artwork |
| `accessibility` | Lifts foreground colors along OKLCH lightness to **WCAG AAA (7.0:1)** and disables wallpaper & shaders | Maximum contrast & readability |

```bash
# Inspect active theme's supported profiles
kiseki profile

# Switch rendering profile
kiseki profile eco
kiseki profile balanced
kiseki profile ultra
kiseki profile static
kiseki profile accessibility

# Quick toggle for live shaders (theme default dynamic tier ↔ static)
kiseki live off
kiseki live on
kiseki live toggle
```

---

## 3. Wallpaper Opacity & Code Safe Zone

- **Code Safe Zone**: themes declare a safe reading zone (`atmosphere.wallpaper.codeSafeZone`). At compile time, `kiseki-shader` injects `kiseki_bg_mask()` and `kiseki_narrow_factor()` to keep left-side text crisp and gently fade artwork in narrow split panes.
- Tune or disable wallpaper anytime without affecting colors or prompts:

```bash
# Lower wallpaper opacity to 18%
kiseki bg 0.18

# Turn wallpaper off (solid/transparent background only)
kiseki bg off

# Restore the theme's default wallpaper opacity
kiseki bg reset
```

---

## 4. Font Stack Customization & Lock

Switching themes applies the theme's recommended open-source font stack by default (matching locally installed faces with CJK / Nerd Font fallbacks, and applying `config.toml#dpiScale` — `1.25×` default — on macOS CoreText to match Windows 96 DPI visual size).

If you prefer keeping your own coding font across every theme switch:

```bash
# Override by Font Catalog ID or literal family name, with optional point size
kiseki font jetbrains-mono-nf 13
kiseki font "Maple Mono NF CN" 12.5

# Lock the font stack so future theme switches never change it
kiseki font --lock

# Set and lock in one command
kiseki font fira-code-nf 13 --lock

# Unlock or reset back to theme defaults
kiseki font --unlock
kiseki font reset
```

Browse or install any of the 16+ curated open-source fonts:

```bash
kiseki fonts status
kiseki fonts list
kiseki fonts install lxgw-wenkai-mono
```

---

## 5. Prompt Toolchains (Oh My Posh & Starship)

Kiseki's managed prompt presets render **32 strictly declarative (ADR-012) built-in toolchain segments** on the left side of line 1, organized into three tiers:

- **Tier 1 (default on)**: `rust`, `bun`, `deno`, `node`, `uv`, `python`, `go`, `java`, `kotlin`, `swift`, `ruby`, `php`, `dotnet`, `elixir`, `zig`, `lua`, `dart`, `cmake` (file-triggered only; `bun`/`deno` automatically hide `node`, and `uv` replaces the plain `python` badge in `uv.lock` repos)
- **Tier 2 (default on)**: `nix-shell` (only appears inside an active Nix shell)
- **Tier 3 (opt-in)**: `docker`, `kubectl`, `terraform`, `aws`, `gcp`, `azure`, `helm`, `flutter`, `gradle`, `maven`, `npm`, `pnpm`, `yarn`

```bash
# Inspect prompt policy & active toolchains
kiseki prompt

# List all 32 built-in toolchains with local binary detection
kiseki prompt list

# Open the interactive Space multi-select checklist (hot-reloads on next prompt)
kiseki prompt toolchains

# Toggle individual IDs or @groups (@tier1/@tier2/@tier3/@js/@py/@cloud/@infra/@build/@pkg/@all)
kiseki prompt enable docker kubectl terraform
kiseki prompt enable @tier3
kiseki prompt disable php ruby

# Non-interactive exact set or reset to defaults (T1+T2)
kiseki prompt toolchains --set rust,bun,uv,docker
kiseki prompt reset
```

---

## 6. Exploring & Updating Community Themes (Kiseki Gallery)

```bash
# Press Tab inside the TUI picker to browse and install directly from Kiseki Gallery
kiseki pick

# Search via CLI
kiseki gallery search sakura --sort downloads
kiseki gallery search --shader --dark --sort trending
kiseki gallery search --category agent --tuned-for claude-code
kiseki gallery info <theme-id>

# Install from Gallery short ID, local folder, .tar.gz archive, or GitHub repo
kiseki theme install <gallery-id>
kiseki theme install github:owner/repo@v1.0.0
kiseki theme install ./my-local-theme --local

# Update all installed Gallery themes
kiseki theme update --all
```
