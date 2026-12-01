# 03 · Coding Agent Themes Guide

[简体中文](./coding-agents.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/agents)

Standard terminal themes focus on shell atmosphere, wallpapers, shaders, and prompts—while **Coding Agent TUIs** (Claude Code, OpenCode, Codex CLI, Pi, Gemini CLI, Charm Crush, Antigravity CLI `agy`) heavily render **Markdown prose, line/word diffs, muted thinking blocks, tool status cards, and permission prompts**.

Kiseki v2 implements a **dual-slot + native multi-agent compilation** system ([RFC-0007](../rfc/0007-coding-agent-themes.md)): keep your favorite anime wallpaper theme on your shell while running an independent, high-legibility theme on your Coding Agents—or let terminal wallpapers and live shaders shine right through.

---

## 1. Supported Coding Agents

| Coding Agent | Adapter ID | Artifact (`generated/`) | Host Target / Integration | Activation Inside Agent |
| :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | `claude-code` | `agents/claude-code.json` | `~/.claude/themes/kiseki.json` (native hot-reload) | Run `/theme` in Claude Code and select `Kiseki` |
| **OpenCode** | `opencode` | `agents/opencode.json` | `~/.config/opencode/themes/kiseki.json` | Pick `kiseki` in OpenCode theme settings |
| **Codex CLI** | `codex` | `agents/codex.tmTheme` | `~/.codex/themes/kiseki.tmTheme` (honors `$CODEX_HOME`) | Run `/theme` and select `kiseki` (or `[tui] theme = "kiseki"` in `config.toml`) |
| **Pi Coding Agent** | `pi` | `agents/pi.json` | `~/.pi/agent/themes/kiseki.json` (honors `$PI_CODING_AGENT_DIR`, native hot-reload) | Open `/settings` → Theme in Pi and select `kiseki` (or `pi --use-theme kiseki`) |
| **Gemini CLI** | `gemini-cli` | `agents/gemini-cli.json` | Lossless JSONC CST patch to `~/.gemini/settings.json` (`ui.customThemes.Kiseki`) | Automatically sets `ui.theme = "Kiseki"` while preserving comments & other keys |
| **Charm Crush** | `crush` | `agents/crush.json` | `~/.config/crush/themes/kiseki.json` | Pick `kiseki` in Crush theme settings |
| **Antigravity CLI (`agy`)** | `agy` | Terminal palette / `Kiseki Agent` profile | Tier 3 ANSI passthrough (detects `~/.gemini/antigravity-cli/settings.json`, never overwrites) | Set `"colorScheme": "terminal"` to inherit Kiseki's palette & shaders |
| **Qoder CLI** | `qoder` | Terminal palette | Detects `qoder` or `qodercli` | Select `ANSI` in `/theme` |
| **Qwen Code** | `qwen-code` | Terminal palette | Detects `qwen` | Select `ANSI` in `/theme` |
| **GitHub Copilot CLI** | `copilot` | Terminal palette | Detects `copilot` | Use `/theme default`. Some elements use Copilot's own colors. |
| **Kimi Code** | `kimi` | `agents/kimi.json` | `~/.kimi-code/themes/kiseki.json` (honors `$KIMI_CODE_HOME`) | Launch `kimi` and select `kiseki` under Custom in `/theme` |
| **MiniMax Code** | `minimax-code` | `agents/minimax-code.json` | `~/.minimax/tui/themes/kiseki.json` (honors `$MINIMAX_DATA_DIR`) | Launch `mcode` and select `kiseki` in `/theme` |
| **StepCode** | `stepcode` | `agents/stepcode.json` | `~/.stepcode/agent/themes/kiseki.json` (honors `$STEP_CODING_AGENT_DIR`) | Run `step --use-theme kiseki` or select the theme in `/settings` |
| **ZCode CLI** | `zcode` | Terminal palette | Detects `zcode` | Launch `zcode` or `zcode tui` to switch the host palette. ZCode controls its own UI colors. |

Select the tools you use in `kiseki agent targets`, choose an agent theme with `kiseki use <theme-id> --target agent`, and run `kiseki agent switch on`. Launching a selected CLI from an interactive shell with the Kiseki hook switches the host palette until it exits. Headless commands such as `kimi -p`, `mcode exec`, `step -p` and `zcode -p` run directly. Each CLI manages its model, context window and key bindings.

On macOS and Linux, all four CLIs work with the Zsh, Bash and Fish hooks. Paths starting with `~` resolve under the current user's home. StepCode normally installs `~/.stepcode/bin/step`. If Smallstep is also installed, the shell uses `PATH` order and switches the palette only for StepCode. ZCode requires a CLI installation that includes `zcode tui`.

**Qoder context window.** After signing in, enter `/context-window` to change the window size or `/context` to inspect usage. In `/model`, rows with multiple window sizes let you select the context column with Space and change tiers with the arrow keys. A custom model may expose a single size. For models supporting 400K, `qoder --context-window 400000` sets it for one session. [Qoder model and context window reference](https://docs.qoder.com/cli/model)

With Qoder 1.1.102 and DeepSeek-V4.1-Flash through Magpie, both direct and Kiseki launches showed one window size of 1,048,576 tokens. In `/context-window --session-only`, the arrow keys changed Thinking Effort. The Context Window row showed a single value. Starting Qoder directly with `--context-window 400000` still showed 1,048,576 in `/context`.

> Every host write runs through the `kiseki-tx` transaction journal. Deselecting an agent, rolling back, or uninstalling cleanly removes its `kiseki.*` theme files or JSON patch.

---

## 2. Dual-Slot State & Automatic `kiseki use` Routing

`state.json` tracks two independent theme slots:

- **Terminal slot (`activeTheme`)**: drives your 7 terminals, shells, prompt, Fastfetch, and Tier 2 dev tools.
- **Agent slot (`agent`)**: defaults to `mode = "follow"` (automatically tracks your terminal theme with zero setup). Applying an `agent` theme or passing `--target agent` flips it to `mode = "independent"`, decoupling terminal switches from Coding Agent switches.

`kiseki use <id>` routes automatically based on `manifest.json#category`:

```bash
# category: "terminal" (including all 4 official packs) -> updates Terminal slot
kiseki use nerv-eva

# category: "agent" -> updates Agent slot (opens Space multi-select on first use)
kiseki use tsukimi-ink

# category: "universal" -> updates both Terminal and Agent slots
kiseki use my-universal-theme

# Explicit cross-slot targeting: apply any terminal theme to your Coding Agents
kiseki use kyoto-sakura --target agent

# Apply to both slots at once
kiseki use shinkai-rain --target all

# Re-link the Agent slot back to following the active terminal theme
kiseki agent follow
```

---

## 3. Detecting & Selecting Target Agents (Space Multi-Select)

Kiseki never silently writes to every agent directory on your machine. It probes installed agents and opens a Ratatui Space multi-select checklist (`Space` toggle, `a` select all detected, `Enter` confirm, `Esc` cancel), saving your selection to `config.toml#agentTargets`:

```bash
# Re-probe installed agents and open the Space multi-select checklist
kiseki agent targets

# Script / non-interactive selection (pass `none` to clear and unhook all agent mounts)
kiseki agent targets --set claude-code,opencode,codex
kiseki agent targets --set none

# Force the target checklist to appear during a theme switch
kiseki use <theme-id> --target agent --select

# Limit a single apply to specific agents
kiseki use <theme-id> --target agent --only claude-code,opencode
```

Filter directly in the interactive TUI picker:

```bash
kiseki pick --agent      # Start in the Coding Agent category filter (includes universal)
kiseki pick --terminal   # Start in the Terminal category filter (includes universal)
```

Inside `kiseki pick`, press `f` or `←`/`→` to cycle `[All] / Terminal / Agent` filters (`[TERM]` / `[AGENT]` / `[BOTH]` badges), with live semantic previews for `tunedFor`, `surfaceMode`, Markdown, and Diff colors.

---

## 4. Transparent Compositing (`surfaceMode`)

Many Coding Agent TUIs paint solid background cells (`SGR 48`) by default, hiding your terminal wallpaper and disabling layered Windows Terminal HLSL shaders. `surfaceMode` puts that choice back in your hands:

```bash
# Follow the theme's default (transparent when wallpaper/shader is present, solid otherwise)
kiseki agent surface auto

# Force transparent canvas so terminal wallpaper & live shaders shine through
kiseki agent surface transparent

# Force solid layered surfaces for maximum card/panel separation
kiseki agent surface solid

# Or override inline during a switch
kiseki use nerv-eva --target agent --surface transparent
```

How `transparent` compiles per agent:
- **Pi Coding Agent**: emits `""` for background slots (best full-transparency support).
- **OpenCode**: emits `"none"` for `background` / `backgroundPanel` / `backgroundElement`.
- **Claude Code**: prefers `base: "dark-ansi"` / `"light-ansi"` so the main canvas stays transparent (some built-in bubbles remain solid upstream).
- **Gemini CLI**: emits `"Background": "none"`.
- **Codex CLI**: omits forced canvas backgrounds in `.tmTheme` to inherit the terminal canvas.
- **Antigravity CLI (`agy`)**: set `"colorScheme": "terminal"` to inherit terminal colors, wallpaper, and live shaders natively.

---

## 5. Side-by-Side Dual Theming: `Kiseki Agent` Terminal Profile

If you run a regular shell in one split and a Coding Agent in another, enable the opt-in **`Kiseki Agent`** terminal profile:

```bash
# Inspect status & generated profile paths
kiseki agent profile

# Enable: syncs a dedicated `Kiseki Agent` profile in Windows Terminal & iTerm2,
# and emits generated/agents/wezterm.lua and generated/agents/kitty.conf
kiseki agent profile on

# Disable and cleanly remove the profile from host terminals
kiseki agent profile off
```

This binds the dedicated terminal profile to your Agent slot's palette and atmosphere—also letting ANSI-passthrough agents like `agy` and Codex CLI run with a distinct palette side-by-side with your main shell.

---

## 6. Importing External Single-Agent Themes

Convert any existing **Claude Code JSON**, **OpenCode JSON**, or **TextMate `.tmTheme`** file into a full Kiseki theme pack (with automatic OKLCH token derivation and WCAG contrast repair):

```bash
# Import a Claude Code JSON theme
kiseki theme import --from claude-code ~/.claude/themes/tokyo.json --id tokyo-agent

# Import an OpenCode JSON theme as a universal pack
kiseki theme import --from opencode ./custom-opencode.json --category universal

# Import a TextMate .tmTheme (Codex / bat / VS Code)
kiseki theme import --from tmtheme ./Catppuccin.tmTheme --id catppuccin-agent

# Validate, install, and activate
kiseki theme validate ./tokyo-agent
kiseki theme install ./tokyo-agent && kiseki use tokyo-agent
```

Browse community agent packs in Kiseki Gallery:

```bash
kiseki gallery search --category agent
kiseki gallery search --tuned-for claude-code
```
