# Contributing to Kiseki Themes Gallery / 投稿指南

Thanks for sharing your theme with the Kiseki community!

> **Never edit `README.md` or `README.zh.md` by hand.** Both are auto-generated from `data/themes/<owner>/<id>.yml` after merge so concurrent PRs never conflict.

## Submit a Theme (1 File PR)

Create `data/themes/<owner>/<id>.yml` where `<owner>` is your lowercase GitHub username/org and `<id>` is your theme's short ID (matching `manifest.json#id`). Your theme's canonical Gallery ID will be `@<owner>/<id>` (users can also install or switch using just `<id>` whenever unambiguous):

```yaml
id: tokyo-midnight
repo: alice/kiseki-tokyo-midnight
subpath: .
track: releases
description:
  en: Deep indigo city-pop palette with subtle live shader glow.
  zh: 深靛蓝都市夜景配色，带柔和动态流光 Shader。
```

### Fields

- `id` (**required**): Kebab-case short ID (`^[a-z0-9][a-z0-9-]{2,47}$`). Must match filename `<id>.yml` and your repo's `manifest.json#id` (unique within your `<owner>` namespace; different authors may share the same slug!). Official IDs (`nerv-eva`, `kyoto-sakura`, `shinkai-rain`, `starlight-8bit`) and `kiseki-*` / `official-*` prefixes are reserved.
- `repo` (**required**): Public GitHub repository `owner/repo`. The lowercase `owner` must match the parent directory `data/themes/<owner>/`.
- `name` (optional): Display title override (a single string or `{ en, zh }` mapping, `<= 64` chars). When omitted, Gallery CI automatically reads `name` and optional `nameI18n: { en, zh }` from your `manifest.json`.
- `subpath` (optional, default `.`): Subdirectory inside a monorepo containing `manifest.json` + `tokens.json`.
- `track` (optional, default `releases`): `releases` tracks your latest SemVer GitHub Release/Tag (falling back to default branch if no release exists yet); `branch` always tracks your default branch.
- `description.en` & `description.zh` (**required**): Bilingual single-line summaries (`<= 240` chars each) displayed in both English and Chinese views of Kiseki Gallery, CLI, and TUI.

### Automated Gate (No Waiting Period, Loose Content Review)

- **No repository age wait**: newly created repos can be submitted immediately as long as they pass `kiseki theme validate`.
- **Automated security gate**: CI downloads your repository and runs `kiseki theme validate --json` (file whitelist, zero scripts/symlinks, `naga` shader validation across eco/balanced/ultra, WCAG AA contrast gate, mandatory `LICENSE` & `CREDITS.md`).
- **Recommended**: add `previews/preview.png` (terminal or agent screenshot) so the storefront displays your real wallpaper/shader or TUI aesthetics. Universal packs can also declare `previews: { "terminal": "...", "agent": "..." }` in `manifest.json` for a side-by-side preview toggle.
- **Coding Agent & Universal themes**: declare `"category": "agent"` (or `"universal"`) and `"tunedFor": ["claude-code", "opencode", ...]` in `manifest.json`—Gallery CI automatically extracts them for category tabs, badges, and `--category` / `--tuned-for` search filters (no extra YAML fields needed). You can also convert existing single-agent themes via `kiseki theme import --from claude-code|opencode|tmtheme <file>`.
- **Zero-PR updates**: after merge, simply tag a new release (or push to default branch) in your own repo. The scheduled probe automatically validates and publishes the update; if a release fails validation, your previous good version stays live untouched until you push a fix.

## Using Open-Source Fonts in Your Theme / 主题字体收录指南

Kiseki ships a curated catalog of **18 popular open-source fonts** out of the box (auto-installed on `kiseki theme install` — users never need to run a second command):

- **Core 4**: `jetbrains-mono-nf`, `maple-mono-nf-cn`, `departure-mono-nf`, `fusion-pixel-12-zh`
- **Community On-Demand 14**: `fira-code-nf`, `caskaydia-cove-nf`, `hack-nf`, `meslo-lg-nf`, `iosevka-nf`, `victor-mono-nf`, `geist-mono-nf`, `monaspace-neon-nf`, `ubuntu-mono-nf`, `commit-mono-nf`, `lxgw-wenkai-mono`, `sarasa-term-sc`, `maple-mono-cn`, `openmono-nerd`

### Adding a New Open-Source Font in the Same PR

If your theme uses another open-source font (`OFL-1.1`, `MIT`, `Apache-2.0`, `UFL-1.0`, or `BSD-3-Clause`) that is not yet in `data/fonts/`, you can add **`data/fonts/<font-id>.yml` in the exact same PR** alongside `data/themes/<owner>/<theme-id>.yml`:

```yaml
id: fantasque-sans-nf
displayName: FantasqueSansM Nerd Font
license: OFL-1.1
licenseUrl: https://raw.githubusercontent.com/belluzj/fantasque-sans/master/OFL.txt
upstreamRepo: ryanoasis/nerd-fonts
version: "3.3.0"
tag: v3.3.0
core: false
assetPattern: "^FantasqueSansMono\\.zip$"
filenamePattern: "^FantasqueSansMNerdFont-(Regular|Bold|Italic|BoldItalic)\\.ttf$"
families:
  macos: ["FantasqueSansM Nerd Font", "FantasqueSansM Nerd Font Mono"]
  windows: ["FantasqueSansM Nerd Font", "FantasqueSansM Nerd Font Mono"]
  linux: ["FantasqueSansM Nerd Font", "FantasqueSansM Nerd Font Mono"]
postScriptNames: ["FantasqueSansMNF-Regular"]
```

CI automatically verifies the license URL, trims the archive down to the matched faces, publishes the trimmed pack to our global + CN CDN mirrors, and updates `fonts/catalog.json` so `kiseki theme install <your-theme>` installs your font automatically!
