# Kiseki Terminal v2 — Community Theme Authoring Guide

[简体中文](./COMMUNITY_THEMES.md) · **English** · [User Guides Index](./guides/README.md)

This guide explains how to scaffold, import, validate, debug, install, and publish a community theme pack for **Kiseki Terminal v2**—covering **Terminal**, **Coding Agent**, and **Universal** themes.

> **Submitting to Kiseki Gallery**: Kiseki Gallery launches alongside **`v2.0.0`** (architecture in [RFC-0006](./rfc/0006-community-theme-gallery.md)). To list your theme, open a **1-file PR** adding `data/themes/<owner>/<id>.yml` (where `<owner>` is your lowercase GitHub username/org) to `nerv-base/kiseki-themes` with **bilingual `description.en` and `description.zh` summaries**—no repository age waiting period. Themes are canonically scoped as `@<owner>/<id>` so different authors can publish themes with the same slug without squatting (and users can still omit `@owner/` whenever the short ID is unambiguous). After merge, every tag/release or default-branch push in your repo is automatically probed, validated with `kiseki theme validate`, and published with **zero follow-up PRs**. We also recommend filling `subtitleI18n: { "en": "...", "zh": "..." }` in `manifest.json` so local and `github:` installs show localized subtitles too.

---

## 1. Quickstart (Scaffold or Import & Validate in 30 Seconds)

### Option A: Scaffold a Fresh Pack

```bash
# 1. Generate a validation-ready dark terminal theme pack (--with-shader adds GLSL + HLSL templates)
kiseki theme init tokyo-midnight \
  --name "Tokyo Midnight" \
  --author "Your Name" \
  --appearance dark \
  --with-shader

# For a light theme, pass --appearance light
# kiseki theme init sakura-daylight --appearance light

# For a Coding Agent or Universal theme, pass --category and --tuned-for
kiseki theme init tsukimi-ink \
  --name "Tsukimi Ink" \
  --author "Your Name" \
  --category agent \
  --tuned-for claude-code,opencode,codex

# 2. Run full validation (whitelist + JSON Schema + naga shader compilation & budget + WCAG 2.1)
kiseki theme validate ./tokyo-midnight

# 3. Install into your local community store and activate
kiseki theme install ./tokyo-midnight
kiseki use tokyo-midnight
```

### Option B: Import an Existing Single-Agent Theme

Already have a **Claude Code JSON**, **OpenCode JSON**, or **TextMate `.tmTheme`** file (Codex / bat / VS Code)? Convert it into a cross-agent, cross-terminal Kiseki theme pack with automatic OKLCH slot derivation and WCAG contrast repair:

```bash
kiseki theme import --from claude-code ./my-claude-theme.json --id my-agent-theme --author "Your Name"
kiseki theme import --from opencode ./my-opencode-theme.json --category universal
kiseki theme import --from tmtheme ./Nord.tmTheme --id nord-agent

# Validate and install
kiseki theme validate ./my-agent-theme
kiseki theme install ./my-agent-theme && kiseki use my-agent-theme
```

Re-install after making edits with `--force`:

```bash
kiseki theme validate ./tokyo-midnight && kiseki theme install ./tokyo-midnight --force
kiseki use tokyo-midnight
```

---

## 2. Pack Directory Specification (Strict Whitelist Sandbox)

To guarantee third-party themes cannot execute arbitrary code, Kiseki enforces a **strict file whitelist** (RFC-0004 §4.2). Any unlisted file, symlink, or executable script is rejected by `kiseki theme validate`:

```text
my-theme/
├── manifest.json         # Required: identity, subtitle/subtitleI18n, category/tunedFor, layers & provenance
├── tokens.json           # Required: 5-layer semantic design tokens (only L1 palette is mandatory)
├── LICENSE               # Required: SPDX-matching license text (e.g. MIT / Apache-2.0)
├── CREDITS.md            # Required: wallpaper, shader & font attribution / licensing notes
├── assets/
│   ├── logo.txt          # Optional: Fastfetch ANSI/TrueColor logo (<= 32 KiB, SGR escapes only)
│   └── wallpaper.png     # Optional: wallpaper image (.png / .jpg / .jpeg / .webp, <= 8192px)
├── previews/
│   ├── preview.png       # Optional: primary screenshot (shown on Gallery web cards & in-terminal via `kiseki pick` / `theme info`)
│   └── agent.png         # Optional: Coding Agent TUI screenshot (linked via manifest.previews)
└── shaders/
    ├── live.glsl         # Optional: parameterized Ghostty GLSL template (<= 256 KiB)
    └── live.hlsl         # Optional: parameterized Windows Terminal HLSL template (<= 256 KiB)
```

### Security & Size Limits

| Rule | Limit |
| :--- | :--- |
| File count / unpacked size | Max `64` files, `<= 30 MiB` total |
| Symlinks & special files | Any symlink, FIFO, or device node is rejected immediately |
| Executable scripts | Rejects `.sh` / `.zsh` / `.bash` / `.fish` / `.ps1` / `.bat` / `.cmd` / `.py` / `.lua` / `.js` / `.exe`, etc. |
| Logo terminal safety audit | `assets/logo.txt` permits only standard SGR color sequences (`\x1b[...m`); OSC/CSI control hijack is blocked |
| Image constraints | `.png` / `.jpg` / `.jpeg` / `.webp` only, max `8192 px` per edge |

---

## 3. Bilingual Metadata (`manifest.json` & Gallery Entry)

To give both English and Chinese users clean localized cards and cross-language search:

- Inside **`manifest.json`** (`nameI18n` is optional—great for anime/localized titles and falls back to `name` when omitted; `subtitleI18n` is recommended):
  ```json
  "name": "Tokyo Midnight",
  "nameI18n": {
    "en": "Tokyo Midnight",
    "zh": "东京午夜"
  },
  "subtitle": "Deep indigo city-pop palette with live glow",
  "subtitleI18n": {
    "en": "Deep indigo city-pop palette with live glow",
    "zh": "深靛蓝都市夜景配色，带柔和动态流光"
  }
  ```
- Inside **`nerv-base/kiseki-themes/data/themes/<owner>/<id>.yml`** (required by Gallery CI; `<owner>` must match the lowercase `repo` owner; `name` is optional and defaults to `manifest.json#name` / `nameI18n`):
  ```yaml
  id: tokyo-midnight
  repo: alice/kiseki-tokyo-midnight
  subpath: .
  track: releases
  # Optional localized display title override (defaults to manifest.json name / nameI18n)
  name:
    en: Tokyo Midnight
    zh: 东京午夜
  description:
    en: Deep indigo city-pop palette with subtle live shader glow.
    zh: 深靛蓝都市夜景配色，带柔和动态流光 Shader。
  ```

---

## 4. 5-Layer Semantic Tokens (`tokens.json`)

Full schemas: [schemas/manifest.v1.schema.json](../schemas/manifest.v1.schema.json) and [schemas/tokens.v1.schema.json](../schemas/tokens.v1.schema.json) (see [RFC-0002](./rfc/0002-theme-schema-and-tokens.md) & [RFC-0007](./rfc/0007-coding-agent-themes.md)).

| Layer | Keys | Required | Purpose |
| :--- | :--- | :---: | :--- |
| **L1** | `palette` | **Yes** | `surfaces` (8-step ramp), `text`, `accents`, `semantic`, `interaction`, `ansi` (16 colors) |
| **L2** | `syntax` / `diff` / `ui` / `markdown` / `agent` | Optional | 19 syntax tokens, line/word diff colors, window/tab/statusline chrome, Markdown typography & Coding Agent semantic slots (deterministically derived from L1 in OKLCH when omitted) |
| **L3** | `atmosphere` | Optional | Window opacity/blur/padding/Mica, wallpaper path/alignment/`codeSafeZone`, live shader templates & params |
| **L4** | `typography` | Optional | Recommended font stack (Font Catalog IDs such as `jetbrains-mono-nf`), size, line-height, ligatures |
| **L5** | `overrides` | Optional | Declarative cursor shape, 6 prompt presets (`tactical-bar` / `shrine-ribbon` / `cinematic-line` / `pixel-frame` / `bubble-pill` / `minimal`), fzf/eza glyphs, Fastfetch title/labels, and per-agent pure-color overrides (`claudeCode` / `opencode` / `pi`) |

> **Zero-code-execution rule**: L5 `overrides.prompt` allows declarative colors and badge labels only—never Oh My Posh `command` segments or Starship `[custom.*]` shell commands. Per-agent L5 overrides accept validated `#RRGGBB` hex colors and enum values only.

### WCAG 2.1 Contrast Gate

`kiseki theme validate` computes WCAG 2.1 contrast ratios automatically:
- Core text, selection, cursor, Markdown prose, and critical agent contrast pairs must meet **WCAG AA minimums** (blocking errors);
- Low-contrast ANSI/syntax pairs produce warnings;
- Switching to `kiseki profile accessibility` lifts foreground colors along the OKLCH lightness axis to **WCAG AAA (7.0:1)** and disables wallpapers & shaders.

---

## 5. Coding Agent & Universal Themes (RFC-0007)

Kiseki separates high-level classification (`terminal` / `agent` / `universal`) from per-agent compilation: author one semantic token file and Kiseki compiles native formats for OpenCode, Claude Code, Codex CLI, Pi, Gemini CLI, Charm Crush, and `agy`.

### `manifest.json` Additions

```json
{
  "category": "agent",
  "tunedFor": ["claude-code", "opencode", "codex"],
  "layers": ["palette", "syntax", "ui", "markdown", "agent", "typography"],
  "preview": "previews/preview.png",
  "previews": {
    "terminal": "previews/terminal.png",
    "agent": "previews/agent.png"
  }
}
```

- `category`: `"terminal"` (default) | `"agent"` | `"universal"` (dual-purpose themes update both terminal & agent slots on `kiseki use`).
- `tunedFor`: whitelisted agent IDs (`opencode`, `claude-code`, `codex`, `pi`, `gemini-cli`, `crush`, `agy`). Used for disclosure and Gallery filtering—**never blocks other agents from using your theme**.
- `previews`: universal packs can ship separate `terminal` and `agent` screenshots; the Gallery modal automatically adds a Terminal / Agent preview toggle.

### `agent.surfaceMode` Transparency Policy

Inside `tokens.json#agent`:
- When omitted, packs with L3 wallpaper/shader default to `"transparent"` (letting terminal artwork and layered HLSL/GLSL shaders show through); otherwise `"solid"`.
- Users can always override with `kiseki agent surface auto|transparent|solid`.

### 3 Progressive Authoring Tiers

1. **Minimal Author**: Define L1 `palette` only—the compiler derives every `markdown`, `agent`, and `diff` slot across all 7 Coding Agents.
2. **Primary-Agent Author**: Tune on the one agent you use daily (e.g., Claude Code), take a screenshot, set `"tunedFor": ["claude-code"]`, and ship.
3. **Flagship Author**: Hand-craft `markdown`, `agent`, and `diff` tokens plus optional L5 `overrides.{claudeCode,opencode,pi}` refinements.

---

## 6. Parameterized Shaders (GLSL / HLSL)

Ship **one** `shaders/live.glsl` (Ghostty) and **one** `shaders/live.hlsl` (Windows Terminal)—never hardcode theme hex colors or duplicate files per tier.

At compile time, `kiseki-shader` injects the following macros and helper functions:
- **Color macros** (`vec3(...)` in GLSL, `float3(...)` in HLSL): `KISEKI_BASE_BG`, `KISEKI_ACCENT_PRIMARY`, `KISEKI_ACCENT_SECONDARY`
- **Quality & environment macros**: `KISEKI_QUALITY_LEVEL` (`1` = Eco, `2` = Balanced, `3` = Ultra), `KISEKI_BG_OPACITY`, `KISEKI_WINDOW_ALPHA`, `KISEKI_SAFE_ZONE_SIDE` (`0` = none, `1` = left, `2` = right, `3` = center), `KISEKI_SAFE_ZONE_START_X`, `KISEKI_SAFE_ZONE_END_X`, `KISEKI_NARROW_FADE_ASPECT`, `KISEKI_IS_LIGHT` (`0` for dark, `1` for light), `KISEKI_Y_IS_DOWN` (`1` on native top-left hosts, `0` when bridged on Linux OpenGL)
- **Custom parameter macros**: `camelCase` keys in `atmosphere.shader.params` map to `KISEKI_PARAM_<SCREAMING_SNAKE>` (e.g. `pulseSpeed` → `KISEKI_PARAM_PULSE_SPEED`; `#RRGGBB` color params automatically emit `vec3(...)` in GLSL and `float3(...)` in HLSL)
- **HLSL wallpaper geometry macros**: `KISEKI_WALLPAPER_ANCHOR`, `KISEKI_WALLPAPER_CONTAIN`, `KISEKI_WALLPAPER_FILL` (derived from `atmosphere.wallpaper.fit` / `alignment` for `kiseki_wallpaper_uv()`)
- **Helper functions**:
  - `kiseki_narrow_factor(res)` (GLSL & HLSL): fades artwork smoothly in narrow split panes.
  - `kiseki_dip_unit(res)` (GLSL) / `kiseki_dip_unit(res, scale)` (HLSL): returns a DIP-normalized reference pixel unit so procedural effects scale consistently across displays.
  - `kiseki_bg_mask(term, uv)` (GLSL only): uses the full `codeSafeZone` (`left` / `right` / `center` / `none`) to preserve crisp code legibility in Ghostty's single-pass postprocess pipeline.
  - `kiseki_wallpaper_uv(uv, screenSize, imgSize, coverage, texelPerPx)` (HLSL only): returns texture coordinates for the theme's `wallpaper.fit` and `wallpaper.alignment`. Both sizes are positive pixel dimensions. Multiply the wallpaper opacity by the output `coverage` to preserve letterboxing with `contain`. Omitted settings use Windows Terminal's defaults of `cover` and `center`. Follow the official HLSL templates by pairing it with `shaderTexture.GetDimensions(texW, texH)`, `uv = saturate(pos.xy / texSize)`, and `shaderTexture.Load(int3(pos.xy, 0))` for pixel-sharp 4K/HiDPI text.

### Coordinate Convention & Automatic Cross-Platform Bridge

- **Kiseki standardizes on a top-left origin (`y = 0.0` at the top, `y = 1.0` at the bottom) across every target**:
  - **Windows Terminal (HLSL / Direct3D 11)**: `tex.y` and `pos.xy / texSize` natively use a top-left origin (`0` top → `1` bottom).
  - **Ghostty on macOS (Metal backend)**: Ghostty's Metal renderer sets `custom_shader_y_is_down = true`, so `fragCoord.y = 0` (`uv.y = 0`) is natively at the top and `1.0` at the bottom.
  - **Ghostty on Linux (OpenGL backend)**: Ghostty's OpenGL renderer uses a bottom-left origin (`custom_shader_y_is_down = false`); `kiseki-shader` automatically injects a zero-Boilerplate bridge when compiling for Linux (flipping `fragCoord.y` into top-left space and remapping `texture(iChannel0, uv)` back to OpenGL texture coordinates), so templates still author against top-left coordinates.
  - **WebGL2 gallery preview**: the site preview wrapper also normalizes `fragCoord.y` to top-left origin (`0` top → `1` bottom).
- **Do not manually add `1.0 - uv.y` when porting HLSL → GLSL**: all Kiseki templates treat `uv.y = 0` as top and `uv.y = 1` as bottom. Manually flipping Y in `live.glsl` renders effects upside down on every platform (`kiseki theme validate` flags this via `shader.parity.y-flip-mismatch`).

### Declared Profiles & Validation Guardrails

- **Declare every tier you implement**: omitting `atmosphere.shader.profiles` in `tokens.json` defaults to `["eco", "balanced"]` (unless `defaultProfile` is `"ultra"`). If your shader implements `#if KISEKI_QUALITY_LEVEL >= 3`, declare `"profiles": ["eco", "balanced", "ultra"]` so both `kiseki profile ultra` and `kiseki theme validate` exercise the Ultra branch (otherwise validation emits `shader.profile.undeclared-ultra`).
- `kiseki theme validate` validates every declared dynamic profile: **GLSL** runs through embedded `naga` parse/validation for both macOS Metal and the Linux OpenGL bridge + lint/TDR budgets; **HLSL** runs through Kiseki's built-in preprocessor + required Windows Terminal contract/structure checks + lint/TDR budgets; `check_shader_parity` additionally flags GLSL/HLSL parameter, Y-flip, and core-macro drift:
  1. Never invert `smoothstep(a, b, x)` (`a < b` is required);
  2. Never divide by raw `alpha` (use `texel.rgb / max(texel.a, 0.001)`);
  3. No unbounded/dynamic loops; texture samples and loop counts must stay within tier TDR budgets (`eco`: ≤ 32 KiB, ≤ 4 samples, depth ≤ 1, ≤ 8 iterations; `balanced`/`ultra`: ≤ 64 KiB, ≤ 16 samples, depth ≤ 2, ≤ 32 iterations);
  4. Omit `#version` and `void main()` in Ghostty GLSL—implement `void mainImage(out vec4 fragColor, in vec2 fragCoord)` directly.

See reference implementations in [themes/nerv-eva/shaders/live.glsl](../themes/nerv-eva/shaders/live.glsl), [themes/nerv-eva/shaders/live.hlsl](../themes/nerv-eva/shaders/live.hlsl), and [themes/kyoto-sakura/shaders/live.glsl](../themes/kyoto-sakura/shaders/live.glsl).

---

## 7. Licensing, Provenance & Fonts

1. **Mandatory `LICENSE` and `CREDITS.md`**: Declare `provenance` in `manifest.json` (`wallpaperOrigin`: `original` | `cc0` | `cc-by` | `licensed` | `none`; `shaderOrigin`: `original` | `mit-adapted` | `none`).
2. **No unlicensed artwork**: Never bundle commercial illustrations, anime screenshots, or third-party wallpapers without explicit permission.
3. **Never bundle font binaries**: `.ttf` / `.otf` / `.woff2` files are disallowed in theme packs. Reference Font Catalog IDs in `tokens.json` (`typography.families`) — **`kiseki theme install` automatically downloads any missing catalog fonts out of the box**:
   - **Core 4** (preinstalled by default): `jetbrains-mono-nf`, `maple-mono-nf-cn`, `departure-mono-nf`, `fusion-pixel-12-zh`
   - **Community On-Demand 12**: `fira-code-nf`, `caskaydia-cove-nf`, `hack-nf`, `meslo-lg-nf`, `iosevka-nf`, `victor-mono-nf`, `geist-mono-nf`, `monaspace-neon-nf`, `ubuntu-mono-nf`, `commit-mono-nf`, `lxgw-wenkai-mono`, `sarasa-term-sc`
   - **Adding another open-source font**: If your theme uses an open-source font (`OFL-1.1`, `MIT`, `Apache-2.0`, `UFL-1.0`, or `BSD-3-Clause`) not yet in the catalog, simply add **`data/fonts/<font-id>.yml` in the same PR** to `nerv-base/kiseki-themes`. CI verifies the license, builds a trimmed font pack, and publishes it to `fonts/catalog.json` immediately after merge (no CLI release needed).

---

## 8. Pre-Release Checklist

```bash
# 1. Full static validation (JSON output shows exact contrast ratios & shader budgets)
kiseki theme validate ./my-theme --json

# 2. Local install & 5-tier rendering verification
kiseki theme install ./my-theme --force
kiseki use my-theme --profile balanced
kiseki profile eco
kiseki profile ultra
kiseki profile static
kiseki profile accessibility

# 3. For Agent or Universal packs, verify both transparent and solid surface modes
kiseki use my-theme --target agent --surface transparent
kiseki agent surface solid

# 4. Cross-theme layer composition test
kiseki compose --palette my-theme --atmosphere starlight-8bit
kiseki compose --reset

# 5. End-to-end diagnostics
kiseki doctor
```
