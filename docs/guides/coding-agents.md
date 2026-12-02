# 03 · Coding Agent 主题指南

**简体中文** · [English](./coding-agents.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/agents)

普通终端（Shell）看重氛围、壁纸、Shader 与 Prompt，而 **Coding Agent TUI**（如 Claude Code、OpenCode、Codex CLI、Pi、Gemini CLI 等）高频渲染 **Markdown 长文、行/词级 Diff、Thinking 推理折叠区、Tool 执行卡片与 Permission 审批警示**。

Kiseki v2 落地了完整的 **双槽位 + 多 Agent 原生编译** 架构（[RFC-0007](../rfc/0007-coding-agent-themes.md)）：你可以用一套终端主题配 Shell，同时给 Coding Agent 独立配置专精主题，还能自由控制是否透出终端壁纸与动态 Shader。

---

## 1. 支持的 Coding Agent

| Coding Agent | Adapter ID | 产物路径（`generated/`） | 宿主落盘路径 / 集成机制 | 启用方式 |
| :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | `claude-code` | `agents/claude-code.json` | `~/.claude/themes/kiseki.json`（原生热重载） | 在 Claude Code 内执行 `/theme` 选择 `Kiseki` |
| **OpenCode** | `opencode` | `agents/opencode.json` | `~/.config/opencode/themes/kiseki.json` | 在 OpenCode 设置中选择 `kiseki` |
| **Codex CLI** | `codex` | `agents/codex.tmTheme` | `~/.codex/themes/kiseki.tmTheme`（尊重 `$CODEX_HOME`） | 在 Codex CLI 执行 `/theme` 选 `kiseki`（或在 `config.toml` 设 `[tui] theme = "kiseki"`） |
| **Pi Coding Agent** | `pi` | `agents/pi.json` | `~/.pi/agent/themes/kiseki.json`（尊重 `$PI_CODING_AGENT_DIR`，原生热重载） | 在 Pi 内打开 `/settings` → Theme 选择 `kiseki`（或 `pi --use-theme kiseki`） |
| **Gemini CLI** | `gemini-cli` | `agents/gemini-cli.json` | 无损 JSONC CST 补丁 `~/.gemini/settings.json`（写入 `ui.customThemes.Kiseki`） | 自动设置 `ui.theme = "Kiseki"`，完整保留原注释与其他配置 |
| **Charm Crush** | `crush` | `agents/crush.json` | `~/.config/crush/themes/kiseki.json` | 在 Crush 主题设置中选择 `kiseki` |
| **Antigravity CLI (`agy`)** | `agy` | 终端色板 / `Kiseki Agent` Profile | Tier 3 终端色板透传（探测 `~/.gemini/antigravity-cli/settings.json`，绝不擅改） | 设为 `"colorScheme": "terminal"` 即可继承 Kiseki 色板与 Shader |
| **Qoder CLI** | `qoder` | 终端色板 | 探测 `qoder` 或 `qodercli` | 在 `/theme` 中选择 `ANSI` |
| **Qwen Code** | `qwen-code` | 终端色板 | 探测 `qwen` | 在 `/theme` 中选择 `ANSI` |
| **GitHub Copilot CLI** | `copilot` | 终端色板 | 探测 `copilot` | 使用 `/theme default`，部分界面颜色由 Copilot 主题指定 |
| **Kimi Code** | `kimi` | `agents/kimi.json` | `~/.kimi-code/themes/kiseki.json`，支持 `$KIMI_CODE_HOME` | 运行 `kimi`，在 `/theme` 的 Custom 分组中选择 `kiseki` |
| **MiniMax Code** | `minimax-code` | `agents/minimax-code.json` | `~/.minimax/tui/themes/kiseki.json`，支持 `$MINIMAX_DATA_DIR` | 运行 `mcode`，在 `/theme` 中选择 `kiseki` |
| **StepCode** | `stepcode` | `agents/stepcode.json` | `~/.stepcode/agent/themes/kiseki.json`，支持 `$STEP_CODING_AGENT_DIR` | 运行 `step --use-theme kiseki`，或在 `/settings` 中选择主题 |
| **ZCode CLI** | `zcode` | 终端色板 | 探测 `zcode` 命令 | 运行 `zcode` 或 `zcode tui` 切换宿主配色。应用内颜色由 ZCode 主题控制 |

在 `kiseki agent targets` 中勾选要使用的工具，再用 `kiseki use <theme-id> --target agent` 指定 Agent 主题。运行 `kiseki agent switch on` 后，在已加载 Kiseki 的交互终端启动这些 CLI 会切换配色，退出时恢复。脚本使用的 `kimi -p`、`mcode exec`、`step -p` 和 `zcode -p` 直接执行。各 CLI 自行管理模型、上下文和按键设置。

macOS 和 Linux 均可在 Zsh、Bash 或 Fish 中使用这四个 CLI。表中的 `~` 表示当前用户的主目录。StepCode 的标准命令路径是 `~/.stepcode/bin/step`；如果同机安装了 Smallstep，Shell 会按 `PATH` 的顺序启动相应程序，只有 StepCode 触发主题切换。ZCode 需要提供 `zcode tui` 的 CLI 安装。

**Qoder 上下文窗口**　登录后输入 `/context-window` 调整窗口大小，`/context` 查看用量。在 `/model` 中，支持多个窗口档位的模型可用空格选中上下文列，再按 `←` / `→` 切换。自定义模型可能只提供一个档位。支持 400K 的模型也可用 `qoder --context-window 400000` 为本次会话指定窗口。[Qoder 模型与上下文窗口说明](https://docs.qoder.com/zh/cli/model)

实测 Qoder 1.1.102 通过 Magpie 使用 DeepSeek-V4.1-Flash 时，直接启动和经过 Kiseki 启动都只显示 1,048,576 tokens。在 `/context-window --session-only` 中，左右键能改变 Thinking Effort，但 Context Window 只有一个值。直接启动加上 `--context-window 400000` 后，`/context` 仍显示 1,048,576。

> 所有 Drop-in 写入均经过 `kiseki-tx` 事务日志管理；当你取消勾选某个 Agent 或执行 `kiseki rollback` / `kiseki uninstall` 时，Kiseki 会干净清理对应的 `kiseki.*` 文件或补丁块。

---

## 2. 双槽位模型与 `kiseki use` 自动路由

`state.json` 维护两个独立槽位：

- **Terminal 槽位（`activeTheme`）**：驱动 7 大终端、Shell、Prompt、Fastfetch 与 Tier 2 工具。
- **Agent 槽位（`agent`）**：默认 `mode = "follow"`（自动跟随主终端主题，零心智负担）；一旦切到 Agent 主题或显式指定 `--target agent`，自动切换为 `mode = "independent"`，之后**切换终端主题与切换 Coding Agent 主题完全互不干扰**。

`kiseki use <id>` 会根据主题 `manifest.json` 里的 `category` 自动路由：

```bash
# category: "terminal"（例如官方 4 套主题）→ 更新终端槽位
kiseki use nerv-eva

# category: "agent" → 更新 Agent 槽位（首次自动弹出空格多选目标 Agent 界面）
kiseki use tsukimi-ink

# category: "universal"（双栖主题）→ 同时更新终端与 Agent 双槽位
kiseki use my-universal-theme

# 跨槽位显式指定：把任意终端主题也套给 Coding Agent
kiseki use kyoto-sakura --target agent

# 或同时应用到终端与 Agent
kiseki use shinkai-rain --target all

# 解除独立 Agent 绑定，恢复跟随主终端主题
kiseki agent follow
```

---

## 3. 探测与空格多选目标 Agent

Kiseki 绝不会未经同意往你本机所有 Agent 目录乱写文件。你可以通过交互式多选框（`Space` 勾选/取消、`a` 全选已探测、`Enter` 确认、`Esc` 取消）精确决定要同步哪些 Agent，选择会持久化到 `config.toml` 的 `agentTargets`：

```bash
# 重新探测本机 Coding Agent 并打开空格多选框
kiseki agent targets

# 脚本 / 非交互方式直接设定目标清单（传 none 清空并安全卸载所有 Agent 挂载）
kiseki agent targets --set claude-code,opencode,codex
kiseki agent targets --set none

# 切换主题时强制重新弹出多选确认屏
kiseki use <theme-id> --target agent --select

# 单次仅针对指定 Agent 落盘
kiseki use <theme-id> --target agent --only claude-code,opencode
```

在交互式选择器 `kiseki pick` 中也可以直接筛选分类：

```bash
kiseki pick --agent      # 直达 Coding Agent 主题视图（含双栖主题）
kiseki pick --terminal   # 直达终端主题视图（含双栖主题）
```

在 `kiseki pick` 界面内按 `f` 或 `←`/`→` 可切换 `[全部] / 终端 / Agent` 过滤，列表条目带 `[TERM]` / `[AGENT]` / `[BOTH]` 徽标，右侧详情栏会自动切换展示 `tunedFor`、`surfaceMode`、Markdown 与 Diff 语义色条。

---

## 4. 立绘与 Shader 的「透底合成」（`surfaceMode`）

很多 Coding Agent TUI 默认会给画布刷一层实心背景色（`SGR 48`），导致终端底层的二次元壁纸和 Windows Terminal 分层 HLSL Shader 被完全盖死。Kiseki 通过 `surfaceMode` 把选择权还给你：

```bash
# 跟随主题默认策略（带壁纸/Shader 主题默认透底，纯色 Agent 主题默认实心）
kiseki agent surface auto

# 强制透底：让底层终端壁纸与动态 Shader 完整透出
kiseki agent surface transparent

# 强制实心底色：最大化 Agent UI 层级对比与卡片边界
kiseki agent surface solid

# 也可以在切主题时一次性指定
kiseki use nerv-eva --target agent --surface transparent
```

各 Agent 在 `transparent` 模式下的技术表现：
- **Pi Coding Agent**：背景槽位输出 `""`，原生全透底支持度最佳。
- **OpenCode**：背景相关字段输出 `"none"`，主画布透出壁纸与 Shader。
- **Claude Code**：优先切换 `base: "dark-ansi"` / `"light-ansi"` 让主画布透底（局部内建气泡受上游限制仍为实心块）。
- **Gemini CLI**：输出 `"Background": "none"`。
- **Codex CLI**：`.tmTheme` 省略强制画布背景，依赖宿主终端调色板。
- **Antigravity CLI (`agy`)**：在配置里设 `"colorScheme": "terminal"` 即可完整继承终端画布、壁纸与动态 Shader。

---

## 5. 同屏双主题：`Kiseki Agent` 专用终端 Profile

如果你习惯**同一台终端左分屏跑普通 Shell、右分屏跑 Coding Agent**，可以开启可选的 `Kiseki Agent` 专用终端 Profile：

```bash
# 查看当前状态及生成的 Profile 产物路径
kiseki agent profile

# 开启：自动为 Windows Terminal / iTerm2 同步独立的 `Kiseki Agent` Profile，
# 并在 generated/agents/ 生成 wezterm.lua 与 kitty.conf
kiseki agent profile on

# 关闭并干净移除宿主终端中的 `Kiseki Agent` Profile
kiseki agent profile off
```

开启后，`Kiseki Agent` Profile 会直接绑定你的 Agent 槽位配色与氛围配置，同时解决 `agy` 与 Codex CLI 外壳和普通 Shell 同屏异色的问题。

---

## 6. 把外部单 Agent 主题导入成 Kiseki 主题包

手头已有喜欢的 Claude Code、OpenCode 或 TextMate `.tmTheme` 主题？用 `kiseki theme import` 把它转换成终端与 Agent 可共用的 Kiseki 主题包（自动补全缺失语义槽并修复不达标 WCAG 对比度）：

```bash
# 导入 Claude Code JSON
kiseki theme import --from claude-code ~/.claude/themes/tokyo.json --id tokyo-agent

# 导入 OpenCode JSON 并标为双栖主题
kiseki theme import --from opencode ./custom-opencode.json --category universal

# 导入 TextMate .tmTheme（适用于 Codex / bat / VS Code 主题）
kiseki theme import --from tmtheme ./Catppuccin.tmTheme --id catppuccin-agent

# 校验、安装并应用
kiseki theme validate ./tokyo-agent
kiseki theme install ./tokyo-agent && kiseki use tokyo-agent
```

也可以在社区市场直接按 Agent 分类和实测目标筛选：

```bash
kiseki gallery search --category agent
kiseki gallery search --tuned-for claude-code
```
