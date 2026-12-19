# 03 · Coding Agent 主题指南

**简体中文** · [English](./coding-agents.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/agents)

普通终端（Shell）看重氛围、壁纸、Shader 与 Prompt，而 **Coding Agent TUI**（如 Claude Code、OpenCode、Codex CLI、Pi、Gemini CLI 等）高频渲染 **Markdown 长文、行/词级 Diff、Thinking 推理折叠区、Tool 执行卡片与 Permission 审批警示**。

Kiseki v2 落地了完整的 **双槽位 + 多 Agent 原生编译** 架构（[RFC-0007](../rfc/0007-coding-agent-themes.md)）：你可以用一套终端主题配 Shell，同时给 Coding Agent 独立配置专精主题，还能自由控制是否透出终端壁纸与动态 Shader。

---

## 1. 支持的 Coding Agent

Kiseki 目前适配 **13 个 Coding Agent**，其中 12 个使用 **Tier 2 原生主题产物**，GitHub Copilot CLI 使用 **Tier 3 终端色板透传**。

| Coding Agent | Adapter ID | 产物路径（`generated/`） | 宿主落盘路径 / 集成机制 | 启用方式 |
| :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | `claude-code` | `agents/claude-code.json` | `$CLAUDE_CONFIG_DIR/themes/kiseki.json`（默认 `~/.claude/themes/`） | **自动**写 `settings.json` 的 `theme = "custom:kiseki"`；也可 `/theme` 选 `Kiseki` |
| **OpenCode** | `opencode` | `agents/opencode.json` | `<config>/themes/kiseki.json`（`$OPENCODE_CONFIG_DIR` / `$XDG_CONFIG_HOME/opencode` / `~/.config/opencode`） | **自动**写 `tui.json` 的 `theme = "kiseki"`；也可 `/themes` |
| **Codex CLI** | `codex` | `agents/codex.tmTheme` | `$CODEX_HOME/themes/kiseki.tmTheme`（默认 `~/.codex/themes/`） | **自动**写 `config.toml` 的 `[tui] theme = "kiseki"`；也可 `/theme` |
| **Pi Coding Agent** | `pi` | `agents/pi.json` | `<agent-dir>/themes/kiseki.json`（`$PI_CODING_AGENT_DIR` / `~/.pi/agent`） | **自动**写 `settings.json` 的 `theme = "kiseki"`；也可 `pi --use-theme kiseki` |
| **Gemini CLI** | `gemini-cli` | `agents/gemini-cli.json` | 无损 JSONC CST 补丁 `~/.gemini/settings.json` 的 `ui.customThemes.Kiseki` | **自动**设 `ui.theme = "Kiseki"`，完整保留原注释与其他配置 |
| **Qwen Code** | `qwen-code` | `agents/qwen-code.json` | 无损补丁 `~/.qwen/settings.json` 的 `ui.customThemes.Kiseki` | **自动**设 `ui.theme = "Kiseki"` |
| **Qoder CLI** | `qoder` | `agents/qoder.json` | 无损补丁 `$QODER_CONFIG_DIR/settings.json`（默认 `~/.qoder/`）的 `ui.customThemes.Kiseki` | **自动**设 `ui.theme = "Kiseki"` |
| **Charm Crush** | `crush` | `agents/crush.json` | `$CRUSH_GLOBAL_CONFIG/themes/kiseki.json`（默认 `~/.config/crush/themes/`） | **自动**写 `crush.json` 的 `options.tui.active_theme = "kiseki"` |
| **Kimi Code** | `kimi` | `agents/kimi.json` | `$KIMI_CODE_HOME/themes/kiseki.json`（默认 `~/.kimi-code/`） | **自动**写 `tui.toml` 的 `theme = "kiseki"`；**无热重载**，需 `/reload-tui` |
| **MiniMax Code** | `minimax-code` | `agents/minimax-code.json` | `<data-dir>/tui/themes/kiseki.json`（`$MINIMAX_DATA_DIR` / `$MAVIS_DATA_DIR` / `~/.minimax`） | **自动**写 `tui/tui-settings.json` 的 `theme = "kiseki"` |
| **StepCode** | `stepcode` | `agents/stepcode.json` | `$STEP_CODING_AGENT_DIR/themes/kiseki.json`（默认 `~/.stepcode/agent/`） | **自动**写 `settings.json` 的 `theme = "kiseki"`；也可 `step --use-theme kiseki` |
| **Antigravity CLI v1.6.1+** | `agy` | `agents/agy.json` | `~/.gemini/antigravity-cli/themes/kiseki.json` | **自动**写 `settings.json` 的 `"colorScheme": "kiseki"`。已打开的会话可执行 `/theme kiseki` |
| **GitHub Copilot CLI** | `copilot` | 终端色板 | Tier 3 终端色板透传 | 使用 `/theme default` |

> **自动激活**只在你在 `kiseki agent targets` 里勾选了该 Agent、且宿主配置文件可写时生效；否则 Kiseki 会降级为「只生成产物」并提示你手动设置。所有写入都经过 `kiseki-tx` 事务日志，取消勾选、`kiseki rollback` 或 `kiseki uninstall` 都会把激活键与补丁块一并还原——**只会删掉 Kiseki 自己写下的值**，你后来改过的值不会被覆盖。

**关于上游能力的实测结论**

- 在 `kiseki agent targets` 中勾选 `agy` 后，Kiseki 会写入 23 个界面色和 13 个语法色。当前主题的界面与 Diff 配色会热重载，Markdown 围栏代码块的语法色需要重启 agy 才生效。若 `agy --version` 低于 1.6.1 或无法识别，Kiseki 仅生成产物。旧版可设置 `"colorScheme": "terminal"` 或执行 `agy update` 升级。[官方主题文档](https://antigravity.google/docs/themes/)
- **ZCode CLI 已从 Kiseki 移除**：它的 TUI 主题是全硬编码 hex，没有主题文件加载器、没有 `themes` 目录、也没有任何自定义主题代码，只按终端调色板亮度推断明暗。原先把它列为「16 色透传 Agent」属于能力夸大。

在 `kiseki agent targets` 中勾选要使用的工具，再用 `kiseki use <theme-id> --target agent` 指定 Agent 主题。运行 `kiseki agent switch on` 后，在已加载 Kiseki 的交互终端启动这些 CLI 会切换配色，退出时恢复。脚本使用的 `agy -p`、`kimi -p`、`mcode exec`、`step -p` 直接执行。各 CLI 自行管理模型、上下文和按键设置。

macOS 和 Linux 均可在 Zsh、Bash 或 Fish 中使用这些 CLI。表中的 `~` 表示当前用户的主目录。StepCode 的标准命令路径是 `~/.stepcode/bin/step`；如果同机安装了 Smallstep，Shell 会按 `PATH` 的顺序启动相应程序，只有 StepCode 触发主题切换。

**Qoder 上下文窗口**　登录后输入 `/context-window` 调整窗口大小，`/context` 查看用量。在 `/model` 中，支持多个窗口档位的模型可用空格选中上下文列，再按 `←` / `→` 切换。自定义模型可能只提供一个档位。支持 400K 的模型也可用 `qoder --context-window 400000` 为本次会话指定窗口。[Qoder 模型与上下文窗口说明](https://docs.qoder.com/zh/cli/model)

> 所有 Drop-in 写入与设置补丁均经过 `kiseki-tx` 事务日志管理；当你取消勾选某个 Agent 或执行 `kiseki rollback` / `kiseki uninstall` 时，Kiseki 会干净清理对应的 `kiseki.*` 文件、补丁块与激活键。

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

各 Agent 在 `transparent` 模式下的技术表现（均按上游实测行为实现）：

| Agent | 透底机制 | 备注 |
| :--- | :--- | :--- |
| **Pi / StepCode** | 5 个背景槽位输出 `""`（上游文档化的「终端默认色」） | 透底支持度最佳；StepCode 还需 `codeInlineBg: ""` |
| **OpenCode** | 9 个背景类键输出 `"none"`（与 `"transparent"` 完全等价） | `selectedListItemText` 与所有前景色保持实色 |
| **Claude Code** | `base` 切到 `dark-ansi` / `light-ansi` | 上游**没有任何 alpha 或 `none` 值**，ANSI preset 是唯一透底手段；局部气泡仍为实心块 |
| **Codex CLI** | `.tmTheme` 全局 `settings` 省略 `background` | 上游根本不读 `settings.background`，画布永远是终端背景；syntect 支持 `#rrggbbaa` alpha |
| **Gemini CLI** | 只靠适配器写 `ui.useBackgroundColor = false` | 主题文件**始终输出实色 hex** `Background`（上游的 `resolveColor` 不认 `none`/`transparent`，写了会被忽略）；上游还会用半行字符给输入框与消息气泡刷实心底，必须关掉这个开关 |
| **Qwen Code** | 只靠适配器写 `ui.useBackgroundColor = false` | 与 Gemini 同源，主题同样始终输出实色 hex；上游在终端背景可知时还会用真实终端背景覆盖 `Background` 并派生 `DarkGray` / `InputBackground` / `MessageBackground` / `FocusBackground` |
| **Qoder CLI** | 无需额外处理 | 上游发现主题背景与终端一致时，会自动用真实终端背景覆盖并派生 `DarkGray` / `InputBackground` / `MessageBackground` / `FocusBackground` |
| **Charm Crush** | 适配器写 `options.tui.transparent = true` | 主题文件里 `"none"` / `"transparent"` 是**非法颜色**，会让整个主题被拒并回落默认；透底只能靠这个全局开关 |
| **Kimi Code** | 天然透底 | 上游 19 个 token 里**没有任何背景槽位**，也没有 `""` 形式，所以一直是透底的（但背景也不可调） |
| **MiniMax Code** | **不支持** | 已安装版本里 `""` 是 falsy，会静默回退到 appearance 默认色，因此 Kiseki 始终输出实色 |
| **Antigravity CLI v1.6.1+** | `base: "terminal"`、`colors.bg: "none"`、`paintScreen: false` | 保留终端背景、Diff 与搜索高亮。实色模式启用 `paintScreen` |
| **GitHub Copilot CLI** | `/theme default` | 非 `github` 家族从查询到的终端颜色派生 |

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

---

## 7. 主题作者：如何对单个 Agent 做深度定制

Kiseki 的语义层（`palette` / `syntax` / `diff` / `markdown` / `agent` / `ui`）会自动推导出每个 Agent 的全部配色。但如果你只想改**某一家** Agent 的某个具体槽位，可以在主题包的 `tokens.json` 里用 `overrides.<agent>` 精确覆写——不用 fork 整个主题。

### 7.1 可用的覆写段

| `overrides` 段 | 覆盖的 Agent | 键数 | 典型用途 |
| :--- | :--- | :--- | :--- |
| `claudeCode` | Claude Code | `base` + 41 色 | 逐个 override token（含 `*Shimmer` 动画色、面板背景、`rate_limit_*`） |
| `opencode` | OpenCode | 6 | `backgroundMenu`、`borderSubtle`、`selectedListItemText`、`thinkingOpacity`、Diff 行号背景 |
| `codex` | Codex CLI | 10 | `accent`（→ `codex.accent`）、Diff 行背景、内联代码背景、6 个 Markdown 角色 |
| `pi` | Pi | 3 | `customMessageBg`、`customMessageLabel`、`thinkingBorder` |
| `stepcode` | StepCode | 2 | `codeInlineBg`、`mdTableHeader`（Pi 之外的两个键） |
| `gemini` | Gemini CLI | 6 | `textResponse`、`borderDefault`、`uiSymbol`、`uiActive`、`uiFocus`、`gradient` |
| `qwenCode` | Qwen Code | 1 | `diffModified`（Gemini 之外的一个键） |
| `qoder` | Qoder CLI | 25 | 扁平键 + 嵌套语义叶（`textSecondary`、`borderFocused`、`status*`） |
| `crush` | Charm Crush | 31 | `base`（继承哪个内置主题）+ 语义层推不出的 30 个 palette 键 |
| `kimi` | Kimi Code | 19 | 全部 19 个 token |
| `minimaxCode` | MiniMax Code | 14 + 13 | `description` + 品牌色 + 13 个 syntax hue |

例：只把 Claude Code 的思考态与 OpenCode 的菜单底色改成自定义值：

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

### 7.2 逃生口：`overrides.passthrough`

上游每次发版都可能加新 token。为了让你不必等 Kiseki 跟进，`overrides.passthrough` 允许按 Agent 名字**原样合并**到产物里（`null` 表示删除该键）：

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

passthrough 在所有类型化覆写**之后**生效，所以它优先级最高。安全约束：只允许 `claude-code` / `opencode` / `codex` / `pi` / `stepcode` / `gemini-cli` / `qwen-code` / `qoder` / `crush` / `kimi` / `minimax-code` / `agy` 这 12 个键；值必须是 JSON 对象；`codex` 的 passthrough 会逐条校验 scope 语法、颜色（3/6/8 位 hex）与 `fontStyle`（`bold` / `underline` / `italic` / `normal`），非法条目直接丢弃——因为 syntect 遇到一个坏值就会让整个主题加载失败、Codex 静默回落到默认主题。

### 7.3 仍然存在的硬边界

- **主题包不能自带 Agent 主题文件**：安装器只接受 `png` / `jpg` / `jpeg` / `webp` 四种资源扩展名，Agent 产物 100% 由编译器生成（ADR-012 零代码执行）。
- **类型化覆写段是白名单**：`tokens.json` 的每个 struct 都是 `deny_unknown_fields`，写错键名会在校验期直接报错，而不是静默忽略。
- **未文档化的上游 token 不在类型化段里**：例如 Claude Code 的 9 个未文档化 token、14 个 `rainbow_*` 与 8 个 `*_FOR_SUBAGENTS_ONLY` 只能通过 `passthrough` 使用。

## 8. 上游能力实测结论

以下结论来自对已安装二进制的实测（`strings -a` 读原生二进制、真实 pty 会话、`ajv` 对上游 schema 校验、以及用 Codex 同版本 `syntect 5.3.0` 加载真实产物），不是文档推断。

| 主题 | 结论 |
| :--- | :--- |
| **Claude Code** | 值校验器只接受 `rgb(r,g,b)` / `#rrggbb` / `#rgb` / `ansi256(N)` / `ansi:<name>`，**没有任何 alpha**；`secondaryText` 与 `thinking` 两个键在上游不存在（0 命中），Kiseki 已不再输出。72 个 override token 中 Kiseki 覆盖 41 个（其余为 9 个未文档化 token、14 个 `rainbow_*`、8 个 `*_FOR_SUBAGENTS_ONLY`）。真实加载验证：`[WARN] [theme] broken.json: invalid JSON` 是唯一 `[theme]` 日志行。 |
| **Codex CLI** | 上游用 **syntect 5.3.0** 解析 `.tmTheme`；`codex.accent` 是唯一专属 scope（`codex.secondary` / `info` / `success` / `warning` / `danger` 均 0 命中）。`status-model` 等 10 个 statusline 角色**不是 TextMate scope**，而是 `Color` 枚举变体，由上游映射到固定 selector 列表再查表——而 selector 只匹配等于或位于其**下层**的 scope，所以 `markup.heading.markdown` 无法覆盖裸 `markup.heading`，Kiseki 因此额外输出 `markup.heading, entity.name.section` / `markup.underline.link` / `constant` 三条规则（共 44 条），确保 10 个角色全部有色。syntect 实测：44 条规则全部解析为非默认样式，`settings.background` 为 `None`（画布永远透底）。 |
| **OpenCode** | 已安装 1.19.6 是**纯 V1**（V2 的 `base`/`light`/`dark` 与 hue 调色板 0 命中）；`"none"` 与 `"transparent"` 完全等价；ANSI 索引必须是 **JSON number**；**没有键白名单**；任一主题文件 JSON 非法会静默把 active theme 重置为 `opencode`；**存在项目级 `<任意祖先>/.opencode/themes/`**；激活键在 `tui.json` 的纯字符串 `theme`（`cli.json` 0 命中）；`thinkingOpacity` 默认 0.6。 |
| **Charm Crush** | 主题文件结构体只有 `{base, 56 个 palette 键}`；`background` **不是** palette 键（用 `bg_base`），`syntax` 不是主题文件字段；内置主题 7 个且 `charmtone` 别名已移除；`options.tui.theme` 不存在，只有 `options.tui.active_theme`；`none` / `transparent` 是非法颜色（会拒掉整个主题）。真实 pty 验证：Kiseki 产物零警告，负控（`bg_base: "none"` 与未知字段）分别触发 `Falling back to the default theme` 与 `Unknown field in theme file`。 |
| **Qoder CLI** | 从 `bundle/qodercli.js` 抽出的内嵌 `CustomTheme` schema 是 `additionalProperties: false`（每层都是），键集与 Kiseki 输出**完全一致、零多余键**（22 个顶层键）。`status.errorDim` / `warningDim` / `AccentYellowDim` / `AccentRedDim` / `background.surface` / `text.code` 在该 bundle 中 0 命中——它们是 Qwen 的键，不是 Qoder 的。测试 `qoder_theme_matches_the_embedded_schema_exactly` 锁定这一点。 |
| **Pi / StepCode** | 两种模式的产物都通过 `ajv` 对上游 `theme.schema.json`（Pi 线上 schema、StepCode `~/.stepcode/bin/theme/theme-schema.json`）的 draft2020 校验。 |
| **Qwen Code** | 34/36 个文档键（缺的两个是可选的 `background.surface` / `background.code`），全部 6 位大写 hex，`createCustomTheme()` 无空槽。 |
| **Antigravity CLI** | 在 v1.6.1 交互会话中从 `nerv-eva` 切换到 `kyoto-sakura`，强调色随文件更新。实色模式通过 OSC 10、11 设置终端前景和背景。 |
| **GitHub Copilot CLI** | `theme` 是闭合枚举（`default` / `github` / `dim` / `high-contrast` / `colorblind`），使用 ANSI 透传。 |
