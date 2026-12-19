# 03 · Coding Agent Themes Guide

[简体中文](./coding-agents.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/agents)

A regular terminal (shell) is all about atmosphere, wallpapers, shaders, and prompts, while **Coding Agent TUIs** (Claude Code, OpenCode, Codex CLI, Pi, Gemini CLI, and others) constantly render **long-form Markdown, line/word-level diffs, collapsed thinking blocks, tool execution cards, and permission approval warnings**.

Kiseki v2 ships a complete **dual-slot + native multi-agent compilation** architecture ([RFC-0007](../rfc/0007-coding-agent-themes.md)): keep one terminal theme for your shell, give your Coding Agents an independent, purpose-built theme, and freely decide whether the terminal wallpaper and live shaders show through.

---

## 1. Supported Coding Agents

Kiseki supports **13 Coding Agents**. Twelve use **Tier 2 native theme artifacts** and GitHub Copilot CLI uses **Tier 3 terminal palette passthrough**.

| Coding Agent | Adapter ID | Artifact path (`generated/`) | Host target path / integration mechanism | Activation |
| :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | `claude-code` | `agents/claude-code.json` | `$CLAUDE_CONFIG_DIR/themes/kiseki.json` (default `~/.claude/themes/`) | **Automatic**: writes `theme = "custom:kiseki"` into `settings.json`; or pick `Kiseki` via `/theme` |
| **OpenCode** | `opencode` | `agents/opencode.json` | `<config>/themes/kiseki.json` (`$OPENCODE_CONFIG_DIR` / `$XDG_CONFIG_HOME/opencode` / `~/.config/opencode`) | **Automatic**: writes `theme = "kiseki"` into `tui.json`; or use `/themes` |
| **Codex CLI** | `codex` | `agents/codex.tmTheme` | `$CODEX_HOME/themes/kiseki.tmTheme` (default `~/.codex/themes/`) | **Automatic**: writes `[tui] theme = "kiseki"` into `config.toml`; or use `/theme` |
| **Pi Coding Agent** | `pi` | `agents/pi.json` | `<agent-dir>/themes/kiseki.json` (`$PI_CODING_AGENT_DIR` / `~/.pi/agent`) | **Automatic**: writes `theme = "kiseki"` into `settings.json`; or `pi --use-theme kiseki` |
| **Gemini CLI** | `gemini-cli` | `agents/gemini-cli.json` | Lossless JSONC CST patch of `ui.customThemes.Kiseki` in `~/.gemini/settings.json` | **Automatic**: sets `ui.theme = "Kiseki"`, fully preserving the original comments and every other setting |
| **Qwen Code** | `qwen-code` | `agents/qwen-code.json` | Lossless patch of `ui.customThemes.Kiseki` in `~/.qwen/settings.json` | **Automatic**: sets `ui.theme = "Kiseki"` |
| **Qoder CLI** | `qoder` | `agents/qoder.json` | Lossless patch of `ui.customThemes.Kiseki` in `$QODER_CONFIG_DIR/settings.json` (default `~/.qoder/`) | **Automatic**: sets `ui.theme = "Kiseki"` |
| **Charm Crush** | `crush` | `agents/crush.json` | `$CRUSH_GLOBAL_CONFIG/themes/kiseki.json` (default `~/.config/crush/themes/`) | **Automatic**: writes `options.tui.active_theme = "kiseki"` into `crush.json` |
| **Kimi Code** | `kimi` | `agents/kimi.json` | `$KIMI_CODE_HOME/themes/kiseki.json` (default `~/.kimi-code/`) | **Automatic**: writes `theme = "kiseki"` into `tui.toml`; **no hot reload** — run `/reload-tui` |
| **MiniMax Code** | `minimax-code` | `agents/minimax-code.json` | `<data-dir>/tui/themes/kiseki.json` (`$MINIMAX_DATA_DIR` / `$MAVIS_DATA_DIR` / `~/.minimax`) | **Automatic**: writes `theme = "kiseki"` into `tui/tui-settings.json` |
| **StepCode** | `stepcode` | `agents/stepcode.json` | `$STEP_CODING_AGENT_DIR/themes/kiseki.json` (default `~/.stepcode/agent/`) | **Automatic**: writes `theme = "kiseki"` into `settings.json`; or `step --use-theme kiseki` |
| **Antigravity CLI v1.6.1+** | `agy` | `agents/agy.json` | `~/.gemini/antigravity-cli/themes/kiseki.json` | **Automatically** sets `"colorScheme": "kiseki"` in `settings.json`. Run `/theme kiseki` in an open session |
| **GitHub Copilot CLI** | `copilot` | Terminal palette | Tier 3 terminal palette passthrough | Use `/theme default` |

> **Automatic activation** only takes effect when you have checked that agent in `kiseki agent targets` *and* its host config file is writable; otherwise Kiseki degrades to "generate the artifact only" and tells you to set the key manually. Every write goes through the `kiseki-tx` transaction journal: unchecking an agent, `kiseki rollback`, or `kiseki uninstall` restores both the activation key and the patched block — **only the values Kiseki itself wrote are removed**, so anything you changed afterwards is never overwritten.

**Measured conclusions about upstream capability**

- Select `agy` in `kiseki agent targets` to install 23 UI colors and 13 syntax colors. The active theme reloads UI and diff colors immediately. Restart agy to refresh syntax colors in fenced Markdown blocks. If `agy --version` reports a version below 1.6.1 or cannot be read, Kiseki only generates the artifact. On older versions set `"colorScheme": "terminal"` or run `agy update`. [Official theme documentation](https://antigravity.google/docs/themes/)
- **ZCode CLI has been removed from Kiseki**: its TUI theme is fully hardcoded hex with no theme file loader, no `themes` directory and no custom-theme code at all — it only infers light/dark from the terminal palette's brightness. Listing it as a "16-colour passthrough agent" was an overstatement of capability.

Check the tools you want to use in `kiseki agent targets`, then pick the agent theme with `kiseki use <theme-id> --target agent`. After `kiseki agent switch on`, launching these CLIs from an interactive terminal that has Kiseki loaded switches the palette and restores it on exit. Headless commands such as `agy -p`, `kimi -p`, `mcode exec` and `step -p` run directly. Each CLI manages its own model, context, and keybinding settings.

On both macOS and Linux these CLIs work under Zsh, Bash, or Fish. `~` in the table means the current user's home directory. StepCode's standard command path is `~/.stepcode/bin/step`; if Smallstep is installed on the same machine, the shell launches whichever program comes first on `PATH`, and only StepCode triggers the theme switch.

**Qoder context window** — after signing in, enter `/context-window` to change the window size and `/context` to inspect usage. In `/model`, models that support several window tiers let you select the context column with Space and switch tiers with `←` / `→`. A custom model may expose only one tier. Models that support 400K also accept `qoder --context-window 400000` to set the window for the current session. [Qoder model and context window reference](https://docs.qoder.com/cli/model)

> Every Drop-in write and settings patch is managed by the `kiseki-tx` transaction journal; when you uncheck an agent or run `kiseki rollback` / `kiseki uninstall`, Kiseki cleanly removes the corresponding `kiseki.*` files, patch blocks, and activation keys.

---

## 2. Dual-Slot Model & Automatic `kiseki use` Routing

`state.json` maintains two independent slots:

- **Terminal slot (`activeTheme`)**: drives the 7 terminals, shells, prompt, Fastfetch, and Tier 2 tools.
- **Agent slot (`agent`)**: defaults to `mode = "follow"` (tracks the main terminal theme automatically, zero mental overhead). Once you switch to an agent theme or pass `--target agent` explicitly, it flips to `mode = "independent"`, after which **switching the terminal theme and switching the Coding Agent theme never interfere with each other**.

`kiseki use <id>` routes automatically based on the theme's `category` in `manifest.json`:

```bash
# category: "terminal" (e.g. the 4 official packs) -> updates the Terminal slot
kiseki use nerv-eva

# category: "agent" -> updates the Agent slot (opens the Space multi-select target picker on first use)
kiseki use tsukimi-ink

# category: "universal" (dual-purpose theme) -> updates both Terminal and Agent slots
kiseki use my-universal-theme

# Explicit cross-slot targeting: apply any terminal theme to your Coding Agents
kiseki use kyoto-sakura --target agent

# Or apply to both terminal and agent at once
kiseki use shinkai-rain --target all

# Release the independent Agent binding and follow the main terminal theme again
kiseki agent follow
```

---

## 3. Detection & Space Multi-Select of Target Agents

Kiseki never scribbles into every agent directory on your machine without consent. An interactive multi-select box (`Space` toggle, `a` select all detected, `Enter` confirm, `Esc` cancel) lets you decide exactly which agents to sync, and the selection is persisted to `agentTargets` in `config.toml`:

```bash
# Re-probe the Coding Agents installed on this machine and open the Space multi-select box
kiseki agent targets

# Script / non-interactive way to set the target list (pass none to clear and safely unhook every agent mount)
kiseki agent targets --set claude-code,opencode,codex
kiseki agent targets --set none

# Force the multi-select confirmation screen to reappear when switching themes
kiseki use <theme-id> --target agent --select

# Write to specific agents only, for a single run
kiseki use <theme-id> --target agent --only claude-code,opencode
```

The interactive picker `kiseki pick` can also filter by category directly:

```bash
kiseki pick --agent      # Jump straight to the Coding Agent theme view (includes dual-purpose themes)
kiseki pick --terminal   # Jump straight to the terminal theme view (includes dual-purpose themes)
```

Inside `kiseki pick`, press `f` or `←`/`→` to cycle the `[All] / Terminal / Agent` filter; entries carry `[TERM]` / `[AGENT]` / `[BOTH]` badges, and the detail pane automatically switches to showing `tunedFor`, `surfaceMode`, and the Markdown and Diff semantic color bars.

---

## 4. See-Through Compositing of Artwork & Shaders (`surfaceMode`)

Many Coding Agent TUIs paint a solid background color (`SGR 48`) over the whole canvas by default, which completely covers the terminal's anime wallpaper and kills layered Windows Terminal HLSL shaders. `surfaceMode` hands that choice back to you:

```bash
# Follow the theme's default policy (transparent by default for wallpaper/shader themes, solid for flat-color agent themes)
kiseki agent surface auto

# Force see-through: let the underlying terminal wallpaper and live shaders show through completely
kiseki agent surface transparent

# Force a solid background: maximize Agent UI layering contrast and card boundaries
kiseki agent surface solid

# Or set it inline while switching themes
kiseki use nerv-eva --target agent --surface transparent
```

How each agent behaves in `transparent` mode (all implemented against measured upstream behavior):

| Agent | See-through mechanism | Notes |
| :--- | :--- | :--- |
| **Pi / StepCode** | 5 background slots emit `""` (the upstream-documented "terminal default color") | Best see-through support; StepCode additionally needs `codeInlineBg: ""` |
| **OpenCode** | 9 background-class keys emit `"none"` (exactly equivalent to `"transparent"`) | `selectedListItemText` and all foreground colors stay solid |
| **Claude Code** | `base` switches to `dark-ansi` / `light-ansi` | Upstream has **no alpha and no `none` value at all**; the ANSI preset is the only see-through mechanism; local bubbles remain solid blocks |
| **Codex CLI** | The `.tmTheme` global `settings` omits `background` | Upstream never reads `settings.background` at all, so the canvas is always the terminal background; syntect honors `#rrggbbaa` alpha |
| **Gemini CLI** | Only the adapter writing `ui.useBackgroundColor = false` | The theme file **always emits a solid hex** `Background` (upstream `resolveColor` does not understand `none` / `transparent` and ignores them); upstream also paints a solid background behind the input box and message bubbles with half-block characters, so that switch must be turned off |
| **Qwen Code** | Only the adapter writing `ui.useBackgroundColor = false` | Same lineage as Gemini, and the theme likewise always emits a solid hex; when the terminal background is known upstream also overrides `Background` with the real terminal background and derives `DarkGray` / `InputBackground` / `MessageBackground` / `FocusBackground` |
| **Qoder CLI** | Nothing extra needed | When upstream finds the theme background matches the terminal, it automatically overrides it with the real terminal background and derives `DarkGray` / `InputBackground` / `MessageBackground` / `FocusBackground` |
| **Charm Crush** | The adapter writes `options.tui.transparent = true` | `"none"` / `"transparent"` are **illegal palette colors** in the theme file and would make the whole theme be rejected and fall back to the default; see-through is only possible through this global switch |
| **Kimi Code** | Naturally see-through | None of the 19 upstream tokens is a **background slot**, and there is no `""` form, so it has always been see-through (but the background is not adjustable either) |
| **MiniMax Code** | **Not supported** | In the installed build `""` is falsy and silently falls back to the appearance default color, so Kiseki always emits a solid color |
| **Antigravity CLI v1.6.1+** | `base: "terminal"`, `colors.bg: "none"`, `paintScreen: false` | Keeps the terminal background and highlights diffs and search matches. Solid mode enables `paintScreen` |
| **GitHub Copilot CLI** | `/theme default` | Non-`github` families derive colors from the queried terminal colors |

---

## 5. Side-by-Side Dual Theming: the `Kiseki Agent` Terminal Profile

If you like to **run a regular shell in one split pane and a Coding Agent in the other**, enable the optional `Kiseki Agent` terminal profile:

```bash
# Inspect the current status and the generated profile artifact paths
kiseki agent profile

# Enable: syncs a dedicated `Kiseki Agent` profile for Windows Terminal / iTerm2,
# and generates wezterm.lua and kitty.conf under generated/agents/
kiseki agent profile on

# Disable and cleanly remove the `Kiseki Agent` profile from the host terminals
kiseki agent profile off
```

Once enabled, the `Kiseki Agent` profile binds directly to your Agent slot's palette and atmosphere configuration, and also solves the problem of `agy` and the Codex CLI shell looking different from a regular shell side by side.

---

## 6. Importing an External Single-Agent Theme as a Kiseki Theme Pack

Already have a Claude Code, OpenCode, or TextMate `.tmTheme` theme you like? `kiseki theme import` converts it into a Kiseki theme pack usable by both terminals and agents (automatically filling missing semantic slots and repairing sub-par WCAG contrast):

```bash
# Import a Claude Code JSON
kiseki theme import --from claude-code ~/.claude/themes/tokyo.json --id tokyo-agent

# Import an OpenCode JSON and mark it as a dual-purpose theme
kiseki theme import --from opencode ./custom-opencode.json --category universal

# Import a TextMate .tmTheme (for Codex / bat / VS Code themes)
kiseki theme import --from tmtheme ./Catppuccin.tmTheme --id catppuccin-agent

# Validate, install, and apply
kiseki theme validate ./tokyo-agent
kiseki theme install ./tokyo-agent && kiseki use tokyo-agent
```

You can also filter the community marketplace directly by agent category and measured targets:

```bash
kiseki gallery search --category agent
kiseki gallery search --tuned-for claude-code
```

---

## 7. For Theme Authors: Deep Customization of a Single Agent

Kiseki's semantic layers (`palette` / `syntax` / `diff` / `markdown` / `agent` / `ui`) automatically derive every color for every agent. But if you only want to change one specific slot of **one particular** agent, you can override it precisely with `overrides.<agent>` in the theme pack's `tokens.json` — no need to fork the whole theme.

### 7.1 Available override segments

| `overrides` segment | Agent covered | Key count | Typical use |
| :--- | :--- | :--- | :--- |
| `claudeCode` | Claude Code | `base` + 41 colors | Override tokens one by one (including `*Shimmer` animation colors, panel backgrounds, `rate_limit_*`) |
| `opencode` | OpenCode | 6 | `backgroundMenu`, `borderSubtle`, `selectedListItemText`, `thinkingOpacity`, diff line-number backgrounds |
| `codex` | Codex CLI | 10 | `accent` (→ `codex.accent`), diff line backgrounds, inline code background, 6 Markdown roles |
| `pi` | Pi | 3 | `customMessageBg`, `customMessageLabel`, `thinkingBorder` |
| `stepcode` | StepCode | 2 | `codeInlineBg`, `mdTableHeader` (the two keys beyond Pi's) |
| `gemini` | Gemini CLI | 6 | `textResponse`, `borderDefault`, `uiSymbol`, `uiActive`, `uiFocus`, `gradient` |
| `qwenCode` | Qwen Code | 1 | `diffModified` (the one key beyond Gemini's) |
| `qoder` | Qoder CLI | 25 | Flat keys plus nested semantic leaves (`textSecondary`, `borderFocused`, `status*`) |
| `crush` | Charm Crush | 31 | `base` (which built-in theme to inherit) plus the 30 palette keys the semantic layers cannot derive |
| `kimi` | Kimi Code | 19 | All 19 tokens |
| `minimaxCode` | MiniMax Code | 14 + 13 | `description` plus brand colors plus 13 syntax hues |

For example, to change only Claude Code's thinking state and OpenCode's menu background to custom values:

```json
{
  "overrides": {
    "claudeCode": {
      "permission": "#FFB454",
      "permissionShimmer": "#FFD08A",
      "rate_limit_fill": "#7AA2F7"
    },
    "opencode": {
      "backgroundMenu": "#1A1420",
      "thinkingOpacity": 0.45
    }
  }
}
```

### 7.2 Escape hatch: `overrides.passthrough`

Upstream may add new tokens with every release. So that you do not have to wait for Kiseki to catch up, `overrides.passthrough` lets you **merge values verbatim** into the artifact by agent name (`null` deletes that key):

```json
{
  "overrides": {
    "passthrough": {
      "claude-code": { "overrides": { "effortUltra": "#FF5A52" } },
      "opencode": { "theme": { "backgroundMenu": "#1A1420" } },
      "crush": { "bg_base": "#0B090A", "experimentalKey": "#FFFFFF" }
    }
  }
}
```

Passthrough is applied **after** all typed overrides, so it has the highest priority. Safety constraints: only these 12 keys are allowed — `claude-code` / `opencode` / `codex` / `pi` / `stepcode` / `gemini-cli` / `qwen-code` / `qoder` / `crush` / `kimi` / `minimax-code` / `agy`; values must be JSON objects; and `codex` passthrough entries are validated one by one for scope syntax, color (3/6/8-digit hex) and `fontStyle` (`bold` / `underline` / `italic` / `normal`), with invalid entries simply dropped — because a single bad value makes syntect fail to load the whole theme and Codex silently falls back to its default theme.

### 7.3 Hard limits that still apply

- **A theme pack may not ship its own agent theme files**: the installer accepts only the four asset extensions `png` / `jpg` / `jpeg` / `webp`, so agent artifacts are 100% compiler-generated (ADR-012 zero code execution).
- **Typed override segments are whitelists**: every struct in `tokens.json` is `deny_unknown_fields`, so a misspelled key name fails validation outright instead of being silently ignored.
- **Undocumented upstream tokens are not in the typed segments**: for example Claude Code's 9 undocumented tokens, 14 `rainbow_*` keys, and 8 `*_FOR_SUBAGENTS_ONLY` keys are reachable only through `passthrough`.

## 8. What upstream verification actually found

The findings below come from exercising the installed binaries (`strings -a` on the native binary, real pty sessions, `ajv` against the upstream schemas, and loading the real artefact with the same `syntect 5.3.0` Codex uses) — not from reading documentation.

| Theme | Finding |
| :--- | :--- |
| **Claude Code** | The value validator only accepts `rgb(r,g,b)` / `#rrggbb` / `#rgb` / `ansi256(N)` / `ansi:<name>` — there is **no alpha at all**; the keys `secondaryText` and `thinking` do not exist upstream (0 hits) and Kiseki no longer emits them. Of the 72 override tokens Kiseki covers 41 (the rest are 9 undocumented tokens, 14 `rainbow_*` and 8 `*_FOR_SUBAGENTS_ONLY`). Real load check: `[WARN] [theme] broken.json: invalid JSON` was the only `[theme]` log line. |
| **Codex CLI** | Upstream parses `.tmTheme` with **syntect 5.3.0**; `codex.accent` is the only Codex-specific scope (`codex.secondary` / `info` / `success` / `warning` / `danger` all 0 hits). The 10 statusline roles such as `status-model` are **not TextMate scopes** — they are `Color` enum variants that upstream maps onto fixed selector lists. A selector only matches a scope equal to or *below* it, so `markup.heading.markdown` cannot cover a bare `markup.heading`; Kiseki therefore also emits `markup.heading, entity.name.section` / `markup.underline.link` / `constant` (44 rules in total) so every role gets a colour. syntect check: all 44 rules resolve to a non-default style and `settings.background` is `None` (the canvas is always see-through). |
| **OpenCode** | The installed 1.19.6 is **pure V1** (V2's `base` / `light` / `dark` and hue palettes are 0 hits); `"none"` and `"transparent"` are exactly equivalent; an ANSI index must be a **JSON number**; there is **no key whitelist**; a single invalid theme file silently resets the active theme to `opencode`; **project-level `<any ancestor>/.opencode/themes/` does exist**; the activation key is the plain string `theme` in `tui.json` (`cli.json` is 0 hits); `thinkingOpacity` defaults to 0.6. |
| **Charm Crush** | The theme file struct is only `{base, 56 palette keys}`; `background` is **not** a palette key (it is `bg_base`) and `syntax` is not a theme-file field; there are 7 built-in themes and the `charmtone` alias is gone; `options.tui.theme` does not exist, only `options.tui.active_theme`; `none` / `transparent` are illegal colours (they reject the whole theme). Real pty check: the Kiseki artefact produced zero warnings while both negative controls (`bg_base: "none"` and an unknown field) triggered `Falling back to the default theme` and `Unknown field in theme file`. |
| **Qoder CLI** | The `CustomTheme` schema embedded in `bundle/qodercli.js` is `additionalProperties: false` at every level, and its key set is **exactly** what Kiseki emits (22 top-level keys, zero extras). `status.errorDim` / `warningDim` / `AccentYellowDim` / `AccentRedDim` / `background.surface` / `text.code` are 0 hits in that bundle — they are Qwen keys, not Qoder keys. The test `qoder_theme_matches_the_embedded_schema_exactly` locks this in. |
| **Pi / StepCode** | Both modes pass `ajv` draft2020 validation against the upstream `theme.schema.json` (Pi's published schema and StepCode's `~/.stepcode/bin/theme/theme-schema.json`). |
| **Qwen Code** | 34 of 36 documented keys (the two missing ones are the optional `background.surface` / `background.code`), all 6-digit uppercase hex, and `createCustomTheme()` has no empty slots. |
| **Antigravity CLI** | Switching from `nerv-eva` to `kyoto-sakura` in a live v1.6.1 session updated the accent color immediately. Solid mode set foreground and background via OSC 10 and 11. |
| **GitHub Copilot CLI** | `theme` is a closed enum (`default` / `github` / `dim` / `high-contrast` / `colorblind`). Kiseki uses ANSI passthrough. |
