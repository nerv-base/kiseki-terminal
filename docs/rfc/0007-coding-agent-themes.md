# RFC-0007: Coding Agent TUI Themes, Dual-Slot Architecture & Multi-Agent Compilation

- **Status**: Implemented (Phases 1–3; official bundled Agent theme deferred per maintainer preference)
- **Applies To**: `kiseki-schema`, `kiseki-state`, `kiseki-compiler`, `kiseki-adapters`, `kiseki-tui`, `kiseki-cli`, `kiseki-gallery`, `site`
- **Related**: [RFC-0002](./0002-theme-schema-and-tokens.md), [RFC-0003](./0003-adapter-contract-and-capabilities.md), [RFC-0004](./0004-shader-pipeline-and-security.md), [RFC-0006](./0006-community-theme-gallery.md)
- **Amends**: ADR-004（应用适配分层） · **Adds**: ADR-017（Terminal / Agent 双槽位与统一 Agent 语义编译）

---

## 1. 背景与设计目标

### 1.1 问题背景

普通终端（Shell）与 Coding Agent TUI（Claude Code、OpenCode、Codex CLI、Pi Coding Agent、Gemini CLI、Charm Crush、Antigravity CLI `agy` 等）在视觉密度、交互语义与渲染物理机制上存在结构性差异：

1. **语义槽位差异**：普通终端强调 L3 氛围（分区壁纸、动态 Shader）与 L5 装饰（Prompt、Fastfetch、FZF）；Coding Agent TUI 高频渲染 **Markdown 长文、行级/词级 Diff、Thinking 推理弱化区、Tool 执行状态卡片、Permission 审批警示、多行输入框与 Shell 边界**。
2. **开源社区极度碎片化**：主流 Coding Agent 均演化出了各自独立的主题格式（OpenCode JSON、Claude Code `~/.claude/themes/*.json`、Codex CLI `~/.codex/themes/*.tmTheme`、Gemini CLI `settings.json#ui.customThemes`、Pi Coding Agent JSON、`agy` 原生 JSON），社区工具大多只服务单一 Agent。
3. **立绘与 Shader 的核心卡点是「背景透底」而非强制禁用**：是否在 Coding Agent 中保留立绘壁纸和动态 Shader 属于用户个人偏好；但在技术上，若 Agent TUI 给网格单元刷实心背景色（`SGR 48`），会直接遮挡终端壁纸并导致 Windows Terminal 分层 HLSL Shader（`t0`/`t1` Source-Over 合成）彻底失效。

### 1.2 核心设计原则（ADR-017）

```mermaid
flowchart LR
    subgraph Author["主题分类层（二元主类 + 双栖）"]
        T1["Terminal 主题"]
        T2["Agent 主题"]
        T3["Universal 双栖主题"]
    end

    subgraph Core["Kiseki 统一语义引擎（单底座 + 双槽位）"]
        Schema["tokens.json (L1-L5 + 可选 markdown/agent)"]
        State["state.json (Terminal 槽位 + Agent 槽位)"]
        Surface["透底策略 (auto / transparent / solid)"]
    end

    subgraph Targets["底层多 Agent 专精编译"]
        TermOut["7 大终端 + Shell / Prompt / Fastfetch"]
        AgentProf["可选终端 Kiseki Agent Profile"]
        OC["OpenCode JSON"]
        CC["Claude Code JSON"]
        CX["Codex CLI .tmTheme"]
        Other["Pi / Gemini CLI / Crush / Qwen Code / Qoder / Kimi / MiniMax Code / StepCode / agy / copilot"]
    end

    T1 --> Schema
    T2 --> Schema
    T3 --> Schema
    Schema --> State
    Surface --> State
    State --> TermOut
    State --> AgentProf
    State --> OC
    State --> CC
    State --> CX
    State --> Other
```

1. **上层二元分类，底层多 Agent 专精**：面向用户与 Kiseki Gallery 只分 `terminal` / `agent`（加 `universal` 双栖），绝不按单个 Agent 切碎主题分类；底层 Compiler & Adapter 为每个主流 Coding Agent 输出原生格式。
2. **作者写一份通吃全部 Agent，渐进精调不劝退**：编写通用语义 Token 即可编译覆盖所有 Agent；用 `tunedFor` 诚实标注作者实测主力；用 L5 白名单 `overrides` 兜底单家独有视觉键。
3. **立绘与 Shader 归还用户选择权**：Agent 主题照常兼容 L3 氛围层，通过 `surfaceMode`（`auto` / `transparent` / `solid`）解决 TUI 实心背景盖死立绘与 Shader 的技术问题。
4. **零破坏老命令 + 探测后空格自选落盘**：保留唯一的 `kiseki use <id>` 按 `category` 自动路由，不引入破坏性的 `kiseki term use`；对 Coding Agent 落盘前先自动探测本机已装 Agent，再通过交互式空格多选框由用户决定安装到哪些 Agent。
5. **100% 向后兼容 `schemaVersion: 1`**：所有新增字段均可选且带确定性默认值，现有 4 套官方主题（保持 `category: "terminal"`）与既有社区主题无需改动即可继续工作。

---

## 2. 主题分类与 `manifest.v1` 增量扩展

在 [schemas/manifest.v1.schema.json](../../schemas/manifest.v1.schema.json) 保持 `schemaVersion: 1` 的前提下新增可选字段：

```json
{
  "$schema": "../../schemas/manifest.v1.schema.json",
  "schemaVersion": 1,
  "id": "tsukimi-ink",
  "name": "Tsukimi Ink",
  "subtitle": "月见墨研 · 低噪点松烟墨与浅葱青 Coding Agent 专注主题",
  "version": "1.0.0",
  "appearance": "dark",
  "category": "agent",
  "tunedFor": ["claude-code", "opencode", "codex"],
  "layers": ["palette", "syntax", "ui", "markdown", "agent", "typography"],
  "preview": "previews/preview.png",
  "previews": {
    "agent": "previews/preview.png"
  }
}
```

### 2.1 新增字段规范

| 字段 | 类型 | 必填 | 默认值 | 语义说明 |
| :--- | :--- | :---: | :--- | :--- |
| `category` | `"terminal" \| "agent" \| "universal"` | 否 | `"terminal"` | 主题主定位。既有主题与官方 4 套终端主题默认视为 `"terminal"` |
| `tunedFor` | `string[]`（白名单枚举） | 否 | `[]` | 声明作者重点实测与精调过的 Agent ID（枚举共 13 项：`opencode`、`claude-code`、`codex`、`pi`、`gemini-cli`、`crush`、`agy`、`qoder`、`qwen-code`、`copilot`、`kimi`、`minimax-code`、`stepcode`）。**仅用于能力披露与市场筛选，绝不阻止其他 Agent 使用该主题**。该枚举必须与 `crates/kiseki-types/src/policy.rs` 的 `KNOWN_CODING_AGENTS` 及 [schemas/manifest.v1.schema.json](../../schemas/manifest.v1.schema.json) 的 `tunedFor.items.enum` 保持同步 |
| `layers` 增量值 | 追加 `"markdown"`、`"agent"` | — | — | 显式声明包内手调了 `markdown` / `agent` 语义段 |
| `previews` | `{ terminal?, agent? }` | 否 | 省略 | 双栖主题可分别提供终端截图与 Agent TUI 截图，Gallery 详情卡支持切换预览 |

### 2.2 主题作者三档渐进创作路径

- **Lv.1 通用极简作者**：仅填 L1 `palette`（+ 可选少量 `agent`/`markdown` 色）→ 由编译器确定性推导全部 Agent 槽位，一次覆盖全部主流 Coding Agent。
- **Lv.2 单主力作者**：作者日常只使用单一 Agent（如 Claude Code）时，只需在主力 Agent 里调校并截取一张预览图，填写 `"tunedFor": ["claude-code"]` 即可发布上架，无需强迫装齐全部 Agent。
- **Lv.3 旗舰精修作者**：完整手调 `markdown` / `agent` / `diff`，并在 L5 `overrides.<agent>` 精修单家独有视觉键；亦可按需附带 L3 壁纸/Shader 及推荐 `surfaceMode`。

---

## 3. Token Schema 增量扩展（`tokens.v1`）

在 [schemas/tokens.v1.schema.json](../../schemas/tokens.v1.schema.json) 中，**L1 `palette`、L3 `atmosphere`、L4 `typography` 保持不变**，仅在 L2 与 L5 做向后兼容的增量扩展：

### 3.1 L2 增量：`diff` 补齐 + 新增 `markdown` 与 `agent`

```json
{
  "diff": {
    "addFg": "#7AD99E",
    "addBg": "#162A24",
    "deleteFg": "#F2798F",
    "deleteBg": "#2F1923",
    "changeFg": "#EBC26E",
    "changeBg": "#29241A",
    "inlineAddBg": "#21463A",
    "inlineDeleteBg": "#4D2334",
    "contextFg": "#8A95A8",
    "hunkHeaderFg": "#7AB6F7"
  },
  "markdown": {
    "text": "#E6E9F0",
    "heading": "#64D9C8",
    "code": "#EBC26E",
    "codeBlockBg": "#0C0E14",
    "blockquote": "#8B95A8",
    "link": "#7AB6F7",
    "strong": "#F5F7FC",
    "emph": "#C4A7F5",
    "hr": "#283042"
  },
  "agent": {
    "surfaceMode": "solid",
    "assistantAccent": "#64D9C8",
    "userMessageBg": "#1A1F2B",
    "userMessageFg": "#E6E9F0",
    "thinkingFg": "#8E96B0",
    "permissionAccent": "#EBC26E",
    "promptBorder": "#64D9C8",
    "shellBorder": "#F2798F",
    "toolPendingBg": "#182334",
    "toolSuccessBg": "#142623",
    "toolErrorBg": "#2B1822",
    "toolTitleFg": "#7AB6F7"
  }
}
```

### 3.2 L1/L2 → `markdown` / `agent` 确定性推导规则与 WCAG 门禁

未显式编写 `markdown` 或 `agent` 字段时，`kiseki-schema::derive` 在 OKLCH 空间执行确定性推导，并纳入 `kiseki theme validate` 对比度检查：

| 目标槽位 | 缺省推导规则 | 最低对比度门禁 |
| :--- | :--- | :--- |
| `diff.contextFg` | `palette.text.secondary` | vs `surfaces.base` ≥ 4.5:1 |
| `diff.hunkHeaderFg` | `palette.semantic.info` | vs `surfaces.base` ≥ 4.0:1 |
| `markdown.text` | `palette.text.primary` | vs `surfaces.base` ≥ 7.0:1 |
| `markdown.heading` | `palette.accents.primary` | vs `surfaces.base` ≥ 4.5:1 |
| `markdown.code` | `syntax.string` | vs `codeBlockBg` ≥ 4.5:1 |
| `markdown.codeBlockBg` | `palette.surfaces.mantle` | — |
| `markdown.blockquote` | `palette.text.muted` | vs `surfaces.base` ≥ 3.0:1 |
| `markdown.link` | `palette.semantic.info` | vs `surfaces.base` ≥ 4.5:1 |
| `markdown.strong` / `emph` | `palette.text.primary` / `palette.accents.tertiary` | ≥ 4.5:1 |
| `markdown.hr` | `ui.border` | — |
| `agent.surfaceMode` | 主题含壁纸或 Shader 时默认 `"transparent"`，否则 `"solid"` | — |
| `agent.assistantAccent` | `palette.accents.primary` | vs `surfaces.base` ≥ 4.0:1 |
| `agent.userMessageBg` / `Fg` | `palette.surfaces.surface0` / `palette.text.primary` | `Fg` vs `Bg` ≥ 4.5:1 |
| `agent.thinkingFg` | `palette.text.muted` | vs `surfaces.base` ≥ **3.0:1** |
| `agent.permissionAccent` | `palette.semantic.warning` | vs `surfaces.base` ≥ 4.0:1 |
| `agent.promptBorder` / `shellBorder` | `ui.borderFocused` / `palette.accents.secondary` | — |
| `agent.toolPendingBg` | `mix_oklch(surfaces.base, semantic.info, 0.14)` | — |
| `agent.toolSuccessBg` | `mix_oklch(surfaces.base, semantic.success, 0.12)` | — |
| `agent.toolErrorBg` | `mix_oklch(surfaces.base, semantic.error, 0.14)` | — |
| `agent.toolTitleFg` | `palette.semantic.info` | vs `toolPendingBg` ≥ 4.5:1 |

### 3.3 L5 单家白名单精修（严禁可执行代码）

在 `tokens.json#overrides` 下增量开放受白名单约束的纯色覆写块：

- `overrides.claudeCode`：`base`（`dark | light | dark-ansi | light-ansi | dark-daltonized | light-daltonized`）、`claude`、`promptBorder`、`bashBorder`、`permission`、`thinking`、`diffAddedWord`、`diffRemovedWord`、`success`、`error`（合计 `base` + 41 色）。
- `overrides.opencode`：`diffAddedLineNumberBg`、`diffRemovedLineNumberBg`、`backgroundMenu`、`borderSubtle`（合计 6 键）。
- `overrides.pi`：`customMessageBg`、`customMessageLabel`、`thinkingBorder`（合计 3 键）。

除上述三段外，现已补齐到与 13 个 Agent 对齐的 11 个类型化覆写段：`claudeCode`、`opencode`、`codex`（10）、`pi`（3）、`stepcode`（2）、`gemini`（6）、`qwenCode`（1）、`qoder`（25）、`crush`（31）、`kimi`（19）、`minimaxCode`（14 + 13）。逐段键名与典型用途见 [Coding Agent 主题指南 §7.1](../guides/coding-agents.md)。每个覆写 struct 均为 `deny_unknown_fields`，写错键名会在校验期直接报错而非静默忽略。

为避免上游发版新增 token 时被迫等 Kiseki 跟进，另开放 `overrides.passthrough.<agent>` 逃生口：只允许 `claude-code` / `opencode` / `codex` / `pi` / `stepcode` / `gemini-cli` / `qwen-code` / `qoder` / `crush` / `kimi` / `minimax-code` / `agy` 这 12 个键，值必须是 JSON 对象，`null` 表示删除该键，并在所有类型化覆写**之后**合并（优先级最高）。`codex` 的 passthrough 会逐条校验 scope 语法、颜色（3/6/8 位 hex）与 `fontStyle`（`bold` / `underline` / `italic` / `normal`），非法条目直接丢弃——因为 syntect 遇到一个坏值就会让整个主题加载失败、Codex 静默回落到默认主题。未文档化的上游 token（如 Claude Code 的 9 个未文档化 token、14 个 `rainbow_*` 与 8 个 `*_FOR_SUBAGENTS_ONLY`）只能通过 passthrough 使用。

所有覆写键均受 `hexColor` 或白名单枚举校验，继续严格遵守 ADR-012 零代码执行红线；主题包不得自带 Agent 主题文件（安装器只接受 `png` / `jpg` / `jpeg` / `webp` 四种资源扩展名，Agent 产物 100% 由编译器生成）。

---

## 4. 立绘与 Shader 的「透底合成」机制

### 4.1 宿主渲染物理边界

- **Windows Terminal（`SHADER_LAYERED_BG`）**：HLSL 接收独立的 `shaderTexture`（`t0`，空背景像素 `a = 0`）与 `imageTexture`（`t1`，壁纸），按 `out.rgb = term.rgb + bgPremul.rgb * (1.0 - term.a)` 合成。只要 Agent TUI 往画布刷实心底色（`term.a = 1.0`），壁纸和整套 HLSL 动态特效会**同时被完全遮蔽**；反之只要 Agent 透底，立绘与特效稳稳垫在文字底层、绝不糊字。
- **Ghostty（`SHADER_POSTPROCESS`）**：GLSL 运行于已合成的 `iChannel0`；当 `background-opacity-cells = false` 时，Agent 刷实心背景会盖死 `background-image` 并削弱依赖壁纸亮度的特效。
- **Kitty / WezTerm / iTerm2**：非默认背景单元格同样覆盖静态壁纸。

### 4.2 `AgentSurfaceMode` 编译行为矩阵

支持 `auto`（默认遵循主题 `agent.surfaceMode`）、`transparent`（强制透出终端立绘与 Shader）、`solid`（强制实心层次底色）：

| Coding Agent | `solid` 编译产物 | `transparent` 编译产物 | 上游技术边界 |
| :--- | :--- | :--- | :--- |
| **OpenCode** | `background: base` / `backgroundPanel: mantle` / `backgroundElement: surface0` | 9 个背景类键（含 `background` / `backgroundPanel` / `backgroundElement`）输出 `"none"`（与 `"transparent"` 完全等价） | 修复现 `render_opencode` 写死实心底色问题；`selectedListItemText` 与所有前景色保持实色；部分版本弹窗遮罩层仍可能变实心黑（在 `doctor` 提示） |
| **Pi Coding Agent** | 填入完整 `userMessageBg` / `tool*Bg` / `base` | 5 个背景槽位输出 `""`（回退终端默认背景） | 原生全透底支持度最佳 |
| **StepCode** | 背景槽位写入实色（与 Pi 同源槽位） | 5 个背景槽位输出 `""`，另需 `codeInlineBg: ""` | 与 Pi 同源；额外需要 `codeInlineBg: ""` 才能完全透底 |
| **Claude Code** | `base: "dark"/"light"` + 完整色值覆写 | `base` 切到 `"dark-ansi"` / `"light-ansi"` | 上游**没有任何 alpha 或 `none` 值**，ANSI preset 是唯一透底手段；主画布可透出立绘/Shader，局部内建气泡/输入框仍为实心块 |
| **Codex CLI** | `.tmTheme` 带 `background: surfaces.base` | `.tmTheme` 全局 `settings` 省略 `background` | 上游根本不读 `settings.background`，画布永远是终端背景；syntect 支持 `#rrggbbaa` alpha；`.tmTheme` 仅控制代码/Diff 高亮，外壳气泡受上游限制 |
| **Gemini CLI** | `"Background": surfaces.base` | 主题写 `"Background": "none"` **＋** 适配器写 `ui.useBackgroundColor = false` | 单靠主题不够：上游会用半行字符给输入框与消息气泡刷实心底，必须关掉 `ui.useBackgroundColor`；新版输入区可能带实心底色 |
| **Qwen Code** | `"Background": surfaces.base` | 主题写 `"Background": "none"` | 与 Gemini 同源；上游不支持 `none`，实际靠终端背景覆盖生效 |
| **Qoder CLI** | 写入实色主题背景 | 无需额外处理 | 上游发现主题背景与终端一致时，会自动用真实终端背景覆盖并派生 `DarkGray` / `InputBackground` / `MessageBackground` / `FocusBackground` |
| **Charm Crush** | `base` 继承内置主题 + 完整 palette | 适配器写 `options.tui.transparent = true` | 主题文件里 `"none"` / `"transparent"` 是**非法颜色**，会让整个主题被拒并回落默认；透底只能靠这个全局开关 |
| **Kimi Code** | 19 个 token 全部写入实色 | 天然透底（无需额外产物） | 上游 19 个 token 里**没有任何背景槽位**，也没有 `""` 形式，所以一直是透底的（但背景也不可调） |
| **MiniMax Code** | 写入实色 | **不支持** | 已安装版本里 `""` 是 falsy，会静默回退到 appearance 默认色，因此 Kiseki 始终输出实色 |
| **Antigravity CLI (`agy`)** | `base: "dark"/"light"`、`colors.bg: surfaces.base`、`paintScreen: true` | `base: "terminal"`、`colors.bg: "none"`、`paintScreen: false` | v1.6.1+ 支持 23 个界面色和 13 个语法色，Markdown 围栏代码块需重启后更新 |
| **GitHub Copilot CLI** | 无产物（Tier 3 终端色板透传） | 提示使用 `/theme default` | `theme` 是闭合枚举，无任何自定义主题入口；非 `github` 家族从查询到的终端颜色派生 |

---

## 5. 双槽位状态模型与配置持久化

### 5.1 `state.json` 双槽位扩展

保持 `schemaVersion: 1`，新增可选 `agent` 块（缺省反序列化为 `AgentSlotMode::Follow`，保证旧状态文件零迁移成本）：

```json
{
  "schemaVersion": 1,
  "generation": 43,
  "activeTheme": "shinkai-rain",
  "rendering": { "profile": "balanced", "crt": false, "bgOpacityOverride": null },
  "agent": {
    "mode": "independent",
    "activeTheme": "tsukimi-ink",
    "surfaceMode": "auto",
    "rendering": {
      "profile": "eco",
      "bgOpacityOverride": null
    },
    "composition": {
      "palette": null,
      "syntax": null,
      "atmosphere": null,
      "typography": null,
      "overrides": null
    }
  }
}
```

- **`mode = "follow"`（默认）**：未单独切换过 Agent 主题时，Agent 槽位跟随 `activeTheme` 解析。
- **`mode = "independent"`**：当用户应用 `category: "agent"` 主题（或显式 `--target agent`）时切换为独立态；此后切换普通终端主题与切换 Coding Agent 主题完全解耦，互不覆盖。

### 5.2 `config.toml` 持久化目标 Agent 清单

新增可选字段 `agentTargets: Option<Vec<String>>`（例如 `agentTargets = ["claude-code", "opencode"]`）：
- `None`：用户尚未做过 Agent 勾选（首次在交互终端应用 Agent 主题时自动触发探测 + 空格多选框）。
- `Some(list)`：记住用户通过空格多选框确认的目标 Coding Agent 列表；后续命令行 `kiseki use <agent-theme>` 默认同步该清单，取消勾选某个 Agent 时由 `kiseki-tx` 自动安全执行对应 Adapter 的 unhook。

### 5.3 同屏共存（Phase 2：可选 `Kiseki Agent` 专用终端 Profile）

为满足“同一终端中左分屏跑普通 Shell、右分屏跑 Coding Agent”的场景，Phase 2 在支持多 Profile 的终端（Windows Terminal、iTerm2、WezTerm、Kitty）提供 opt-in 生成独立 **`Kiseki Agent` Profile**，绑定 `state.agent` 槽位的色板、字体与氛围配置（同时解决 `agy` 与 Codex CLI 外壳与普通 Shell 同屏异色的问题）。

---

## 6. CLI 命令面与 `kiseki pick` 交互规范

### 6.1 统一命令路由（不破坏 `kiseki use`，不拆 `kiseki term use`）

| 命令 | 行为规范 |
| :--- | :--- |
| `kiseki theme install <src>` | **不指定 Agent**。统一下载、校验并解包到本地主题库，供所有终端与 Coding Agent 复用 |
| `kiseki use <id>` | 按主题 `manifest.category` 自动路由：<br>• `terminal` → 更新 Terminal 槽位（与现版完全一致）<br>• `agent` → 更新 Agent 槽位（首次未选 `agentTargets` 或传 `--select` 时弹空格多选框；已选则沿用上次勾选）<br>• `universal` → 同时更新双槽位 |
| `kiseki use <id> --target <terminal\|agent\|all>` | 显式跨槽位指定目标（例如将普通终端主题套给 Agent，或仅切双栖主题的其中一侧） |
| `kiseki use <id> --select` | 强制弹出交互式空格多选框重新勾选本次及后续要同步的 Coding Agent |
| `kiseki use <id> --only <agents>` | 非交互 / 脚本模式显式指定目标 Adapter（如 `--only claude-code,opencode`） |
| `kiseki agent targets` | 重新探测本机 Coding Agent 并弹出空格多选框（新增勾选立即落盘，取消勾选安全清理对应 `themes/kiseki.*`） |
| `kiseki agent surface <auto\|transparent\|solid>` | 快捷切换 Agent 透底/实心模式并重编译同步已选 Agent |
| `kiseki agent follow` | 解除独立 Agent 绑定，恢复跟随普通终端主主题 |
| `kiseki status [--json]` | 同时展示 **Terminal 槽位** 与 **Coding Agent 槽位**（主题、透底模式、已勾选目标及就绪状态） |
| `kiseki theme init <id> --category <terminal\|agent\|universal>` | 生成对应分类的合规脚手架（`agent` 模式自动包含精炼 `markdown` / `agent` 模板字段与 `tunedFor`） |
| `kiseki gallery search [--category ...] [--tuned-for ...]` | 支持按场景分类与主力实测 Agent 筛选社区主题 |

### 6.2 探测 + 空格多选框交互规范（`kiseki-tui`）

当用户需要选择要落盘的目标 Coding Agent 时，引擎先并发探测所有已注册的 `AdapterKind::AgentTui` 适配器，并拉起 Ratatui 多选视图：

```text
╭─ 选择要应用「Tsukimi Ink」的 Coding Agent ──────────────────────────╮
│  ↑/↓ 移动  ·  Space 勾选/取消  ·  a 全选已探测  ·  Enter 确认       │
│                                                                     │
│  ❯ [✓] Claude Code     已探测 (~/.claude)         · 原生热重载      │
│    [✓] OpenCode        已探测 (~/.config/opencode) · 支持透明透底   │
│    [ ] Codex CLI       已探测 (~/.codex)          · .tmTheme 高亮   │
│    [ ] Pi Agent        未检测到                   · 全透明透底      │
│    [ ] Gemini CLI      未检测到                   · customThemes    │
│    [✓] Antigravity CLI 已探测 (~/.gemini/...)     · 原生 JSON       │
╰─────────────────────────────────────────────────────────────────────╯
```

- **排序与预选**：已探测到的 Agent 排在前面；若已有 `config.toml#agentTargets` 则预填上次勾选，首次选择时默认预选已探测到的 Drop-in 型 Agent 并等待用户空格增删与回车确认（`Esc` 取消零写入）。
- **交互一致性**：
  - 在 **`kiseki pick`** 中选中 Agent 主题回车时，每次都进入该确认屏（预填上次勾选，直接再按回车即沿用，按空格可随时微调）；
  - 在命令行 **`kiseki use <agent-theme>`** 中，首次未选或传入 `--select` 时弹出该确认屏，已有记忆时直接同步以保持 CLI 快捷性（若探测到新装 Agent 则打印 1 行追加提示）。

### 6.3 `kiseki pick` 分类升级

在现有 `本地主题 │ ✦ 社区市场 [Tab]` 双 Tab 上增量升级：
- 列表顶部新增轻量分类过滤条：`[全部]  终端  Agent`（支持 `f` 或 `←`/`→` 切换，CLI 支持 `kiseki pick --terminal` / `kiseki pick --agent` 直达）；
- 列表条目附带 `[TERM]` / `[AGENT]` / `[BOTH]` 徽标；
- 详情面板根据分类切换预览信息（Terminal 侧展示壁纸/Shader/Prompt 摘要；Agent 侧展示 `tunedFor`、`surfaceMode`、Diff 与 Markdown 语义色条）；
- 选中 `[TERM]` 主题回车直接切终端；选中 `[AGENT]` 主题回车（若来自社区市场先安全安装校验）进入空格多选目标 Agent 确认屏后落盘。

---

## 7. 多 Coding Agent 适配矩阵与分阶段实施路线

修订 **ADR-004**（将已具备原生主题文件接口的 Claude Code、Codex CLI 从 Tier 3 升格为 Agent 专属原生编译目标）：

| 阶段 | 目标范围 | 编译产物（`<kiseki_config>/generated/`） | 宿主落盘路径与策略 |
| :--- | :--- | :--- | :--- |
| **Phase 1 (P0)** | Schema / State / TUI 核心 | `manifest.v1` + `tokens.v1` + `state.agent` + `config.agentTargets` + 空格多选框 + `kiseki pick` 分类筛选 | 向后兼容升级，现有 4 套官方主题保持 `category: "terminal"`，新增 1 套官方 Agent 主题 |
| **Phase 1 (P0)** | **OpenCode** | `generated/agents/opencode.json`（保留 `generated/opencode.json` 兼容路径） | `~/.config/opencode/themes/kiseki.json`（Drop-in；补齐 `markdown*`、完整 `diff*` 与 `"none"` 透底） |
| **Phase 1 (P0)** | **Claude Code** | `generated/agents/claude-code.json` | `~/.claude/themes/kiseki.json`（Windows: `%USERPROFILE%\.claude\themes\kiseki.json`；Drop-in，原生热重载） |
| **Phase 1 (P0)** | **Codex CLI** | `generated/agents/codex.tmTheme` | `~/.codex/themes/kiseki.tmTheme`（尊重 `$CODEX_HOME`；Drop-in，复用现 `.tmTheme` 编译器） |
| **Phase 2 (P1)** | **Pi Coding Agent** | `generated/agents/pi.json` | `~/.pi/agent/themes/kiseki.json`（Drop-in，原生 `""` 全透底） |
| **Phase 2 (P1)** | **Gemini CLI** | `generated/agents/gemini-cli.json` | `~/.gemini/settings.json`（无损局部 JSON Patch 或独立 Extension） |
| **Phase 2 (P1)** | **Charm Crush** | `generated/agents/crush.json` | `$XDG_CONFIG_HOME/crush/themes/kiseki.json`（Drop-in）；自动写 `crush.json` 的 `options.tui.active_theme = "kiseki"` |
| **Phase 2 (P1)** | **Qwen Code** | `generated/agents/qwen-code.json` | `~/.qwen/settings.json`（无损补丁 `ui.customThemes.Kiseki`；自动设 `ui.theme = "Kiseki"`） |
| **Phase 2 (P1)** | **Qoder CLI** | `generated/agents/qoder.json` | `$QODER_CONFIG_DIR/settings.json`（默认 `~/.qoder/`；无损补丁 `ui.customThemes.Kiseki`；自动设 `ui.theme = "Kiseki"`） |
| **Phase 2 (P1)** | **Kimi Code** | `generated/agents/kimi.json` | `$KIMI_CODE_HOME/themes/kiseki.json`（默认 `~/.kimi-code/`；Drop-in）；自动写 `tui.toml` 的 `theme = "kiseki"`；**无热重载**，需 `/reload-tui` |
| **Phase 2 (P1)** | **MiniMax Code** | `generated/agents/minimax-code.json` | `<data-dir>/tui/themes/kiseki.json`（`$MINIMAX_DATA_DIR` / `$MAVIS_DATA_DIR` / `~/.minimax`；Drop-in）；自动写 `tui/tui-settings.json` 的 `theme = "kiseki"` |
| **Phase 2 (P1)** | **StepCode** | `generated/agents/stepcode.json` | `$STEP_CODING_AGENT_DIR/themes/kiseki.json`（默认 `~/.stepcode/agent/`；Drop-in）；自动写 `settings.json` 的 `theme = "kiseki"` |
| **Phase 2 (P1)** | **Antigravity CLI (`agy`)** | `generated/agents/agy.json` | v1.6.1+ 写入 `~/.gemini/antigravity-cli/themes/kiseki.json`，自动设置同一配置目录下 `settings.json` 的 `colorScheme = "kiseki"`。旧版或版本未知时仅生成产物 |
| **Phase 2 (P1)** | **GitHub Copilot CLI** | 终端色板 | Tier 3 终端色板透传，`doctor` 提示使用 `/theme default` |
| **Phase 2 (P1)** | **同屏 Profile & 市场分类** | 终端可选 `Kiseki Agent` Profile；Gallery `index.json` 新增 `category` / `tunedFor` / `supportsTransparent` | WT / iTerm2 / WezTerm / Kitty 同屏双主题；官网 `#gallery` 与 CLI 市场支持按 `Terminal / Agent` 筛选 |
| **Phase 3 (P2)** | **社区主题升维导入** | `kiseki theme import --from claude-code\|opencode\|tmtheme <path>` | 一键将单 Agent 社区主题转换为跨 Agent / 跨终端的标准 Kiseki 主题包 |

> **自动激活已实现（全部 Tier 2 Agent）**：当用户在 `kiseki agent targets` 里勾选了某个 Agent 且其宿主配置文件可写时，Kiseki 除了生成 `generated/agents/*` 产物，还会直接写入该宿主自己的主题键——Claude Code `settings.json` 的 `theme = "custom:kiseki"`；OpenCode `tui.json` 的 `theme = "kiseki"`；Codex `config.toml` 的 `[tui] theme = "kiseki"`；Pi `settings.json` 的 `theme = "kiseki"`；StepCode `settings.json` 的 `theme = "kiseki"`；Gemini CLI `ui.theme = "Kiseki"`；Qwen Code / Qoder `ui.theme = "Kiseki"`；Crush `crush.json` 的 `options.tui.active_theme = "kiseki"`；Kimi `tui.toml` 的 `theme = "kiseki"`（无热重载，需 `/reload-tui`）；Antigravity CLI v1.6.1+ `settings.json` 的 `colorScheme = "kiseki"`；MiniMax Code `tui/tui-settings.json` 的 `theme = "kiseki"`。宿主配置文件不可写时降级为「只生成产物」并提示手动设置。取消勾选、`kiseki rollback` 或 `kiseki uninstall` 都会还原这些激活键与补丁块，且**只会删掉 Kiseki 自己写下的值**。

---

## 8. 安全红线与兼容保障

1. **零代码执行红线（ADR-012）**：所有新增的 `markdown`、`agent` 及 L5 类型化覆写段（`overrides.{claudeCode,opencode,codex,pi,stepcode,gemini,qwenCode,qoder,crush,kimi,minimaxCode}`）仅允许严格校验的 `#RRGGBB` 色值与白名单枚举，绝不引入脚本或命令字段；`overrides.passthrough` 虽按 Agent 名原样合并，但同样只接受 JSON 对象并按 Agent 校验值类型（`codex` 逐条校验 scope 语法、3/6/8 位 hex 与 `fontStyle` 枚举），且主题包不得自带 Agent 主题文件（安装器只接受 `png` / `jpg` / `jpeg` / `webp`）。
2. **宿主配置零侵入（ADR-008）**：Drop-in 型 Agent 仅在各自 `themes/` 目录维护 `kiseki.*` 文件；所有落盘、取消勾选清理与回滚继续统一经过 `kiseki-tx` 事务引擎、Symlink 安全写入与 `--render-only` 降级保护。
3. **激活键补丁只写自己的值（`PatchAgentSetting`）**：新增的 `PatchAgentSetting` 操作只在宿主配置文件里写入 Kiseki 自己的主题键（以及 `ui.customThemes.Kiseki` / `options.tui.transparent` 等补丁块），不触碰任何其他键、注释或格式；清理时仅当该值仍等于 Kiseki 写入的值才移除，用户事后改过的值不会被覆盖或删除。
4. **离线零网络底线（ADR-015 / ADR-016）**：所有 Agent 探测、多选、编译与落盘路径 100% 离线运行，仅在显式市场浏览/远程安装时走 `kiseki-gallery`。
