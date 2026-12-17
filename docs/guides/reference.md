# 06 · CLI、配置与环境变量参考

**简体中文** · [English](./reference.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/cli)

本章为 **Kiseki Terminal v2** 完整命令行接口、`config.toml` 配置键、跨平台目录布局与环境变量的权威速查手册。

---

## 1. 全局参数（适用于所有子命令）

| 参数 | 说明 |
| :--- | :--- |
| `--json` | 输出机器可读的稳定 JSON 结果（适合脚本与 CI 集成） |
| `-q`, `--quiet` | 抑制非必要的人机提示输出 |
| `--render-only` | 仅在 `generated/` 编译输出产物，不改动任何宿主配置文件 |
| `--dry-run` | 预览完整事务规划与受影响文件，不写入磁盘 |
| `--lang <auto\|zh\|en>` | 覆盖 CLI / TUI / `--help` 显示语言（优先级：`--lang` > `KISEKI_LANG` > `config.toml` > 系统语言） |

---

## 2. 完整 CLI 命令速查

### 日常切换与外观定制

| 命令 | 常用参数与说明 |
| :--- | :--- |
| `kiseki init` | 交互初始化向导；支持 `--non-interactive`、`--aliases`（开启 `theme`/`themes` 别名）、`--render-only` |
| `kiseki pick` | 交互式 TUI 选择器（实时预览、`Esc` 零副作用撤回、`Tab` 逛社区市场）；支持 `--terminal` / `--agent` 直达分类 |
| `kiseki use <id>` | 按主题 `category` 自动路由至终端或 Agent 槽位；支持 `--target <terminal\|agent\|all>`、`--select`、`--surface <auto\|transparent\|solid>`、`--profile <tier>`、`--appearance <auto\|dark\|light>`、`--session`、`--only <adapters>` |
| `kiseki compose` | 按层混搭：`--palette` / `--syntax` / `--atmosphere` / `--typography` / `--overrides` / `--prompt <id\|palette-only\|none>` / `--reset` |
| `kiseki profile [tier]` | 省略参数查看当前与支持档位；传入 `static` / `eco` / `balanced` / `ultra` / `accessibility` 切换渲染档位 |
| `kiseki live [on\|off\|toggle]` | 快速开关动态 Shader（或直接传入档位名） |
| `kiseki bg <0..1\|off\|reset>` | 调整壁纸不透明度、关闭壁纸或恢复主题默认值 |
| `kiseki font [style] [size]` | 覆盖字体栈或字号；支持 `--lock` / `--unlock` 或 `kiseki font reset` |
| `kiseki prompt [status\|list\|toolchains\|enable\|disable\|policy\|reset]` | 查看或开关 Prompt 工具链段（支持 Tier 1 语言/运行时含 `bun`/`uv`、Tier 2 `nix-shell`、Tier 3 云/容器/构建与包管理，`toolchains` 打开空格多选框或 `--set` 非交互设置，支持 `@tier3`/`@cloud`/`@infra`/`@build`/`@pkg`/`@all` 分组） |
| `kiseki status` | 查看终端与 Coding Agent 双槽位、宿主适配器、产物与依赖摘要（支持 `--json`） |
| `kiseki fetch` | 使用当前主题渲染 Fastfetch 系统信息卡 |

### Coding Agent 专属命令

| 命令 | 说明 |
| :--- | :--- |
| `kiseki agent targets [--set <ids\|none>]` | 探测本机 Coding Agent 并以空格多选写入目标（或 `--set` 非交互设置 / `none` 清空卸载） |
| `kiseki agent surface <auto\|transparent\|solid>` | 切换 Coding Agent 画布透底或实心模式并重编译同步 |
| `kiseki agent follow` | 解除独立 Agent 槽位绑定，恢复跟随主终端主题 |
| `kiseki agent profile [on\|off\|status]` | 查看或开关同屏独立的 `Kiseki Agent` 终端 Profile（WT / iTerm2 / WezTerm / Kitty） |
| `kiseki agent switch [on\|off\|status]` | 查看或开关在交互终端启动已选 Coding Agent 时的就地自动换肤（退出自动还原） |
| `kiseki agent hud [on\|off\|status]` | 查看或开关 Pi Coding Agent 透明 8-Bit HUD 扩展 |

### 主题包与社区市场

| 命令 | 说明 |
| :--- | :--- |
| `kiseki theme list` | 列出内置官方与本地已安装的社区主题 |
| `kiseki theme info [id]` | 查看元数据、支持档位、视觉摘要与 WCAG 对比度（也支持 `kiseki theme <id> info`） |
| `kiseki theme init <id>` | 生成合规脚手架；支持 `--dir`、`--name`、`--author`、`--appearance <dark\|light>`、`--category <terminal\|agent\|universal>`、`--tuned-for <ids>`、`--with-shader`、`--force` |
| `kiseki theme import --from <fmt> <path>` | 从 `claude-code` / `opencode` / `tmtheme` 一键转换标准主题包（自动补全槽位与 WCAG 修复）；支持 `--id`、`--dir`、`--name`、`--author`、`--category`、`--force` |
| `kiseki theme validate <path>` | 全量安全门禁校验（白名单 + Schema + `naga` Shader + WCAG 2.1） |
| `kiseki theme install <target>` | 支持本地目录、`.tar.gz`、Gallery 短 ID 或 `github:owner/repo[@ref][#subpath]`；支持 `--force`、`--local`、`--gallery`、`--no-fonts` |
| `kiseki theme update [id\|--all]` | 检查并更新单个或全部来自 Kiseki Gallery 的已装主题 |
| `kiseki theme remove <id>` | 删除已安装的社区主题包 |
| `kiseki gallery search [query]` | 搜索社区市场；支持 `--sort <trending\|downloads\|stars\|updated\|newest>`、`--dark`、`--light`、`--category`、`--tuned-for`、`--shader`、`--wallpaper`、`--tag`、`--refresh` |
| `kiseki gallery info <id> [--refresh]` | 查看社区主题详情、能力披露、下载/Star 指标与 Release Notes |
| `kiseki gallery refresh` / `sources` | 强制刷新市场索引缓存 / 查看当前启用的索引源 |

### 依赖、字体、维护与安全恢复

| 命令 | 说明 |
| :--- | :--- |
| `kiseki deps [install]` | 查看工具来源与能力；`install` 并行安装工具与核心字体（支持 `--skip-fonts` / `--only-fonts` / `--only-tools` / `--font <id>` / `--concurrency` / `--mirror` / `--force`） |
| `kiseki fonts status\|list\|install` | 检查本机字体、浏览 16+ 开源字体目录（`--refresh`）、并行安装（`theme` / `all` / `<font-id>`） |
| `kiseki update [check\|channel\|mute\|unmute]` | 自更新主程序（`--check` / `--channel` / `--prerelease` / `--version` / `--with-fonts` / `--skip-deps` / `--force`）、切换持久更新渠道或静音更新提醒 |
| `kiseki doctor [--fix]` | 全链路诊断；加 `--fix` 自动清理过期锁与崩溃残余预览会话 |
| `kiseki rollback [tx-id\|--list]` | 列出历史事务快照，或回滚到上一次 / 指定事务 |
| `kiseki recover --safe [--rollback]` | 紧急安全逃生：强制切回 `static` 模式、关闭 Shader、修复损坏状态 |
| `kiseki shell-init <zsh\|bash\|fish\|pwsh>` | 输出零 fork Shell 初始化同步脚本 |
| `kiseki completions <shell>` | 生成 `bash` / `zsh` / `fish` / `powershell` / `elvish` 自动补全脚本 |
| `kiseki migrate [--apply]` | 探测并可逆迁移 Kiseki v1 旧版安装（自动先做完整只读备份） |
| `kiseki uninstall [--purge]` | 干净撤销所有宿主挂载；加 `--purge` 同时删除本地配置、主题与事务日志 |

---

## 3. `config.toml` 全字段参考

配置文件默认路径：
- **macOS / Linux**：`$XDG_CONFIG_HOME/kiseki/config.toml`（默认 `~/.config/kiseki/config.toml`）
- **Windows**：`%USERPROFILE%\.config\kiseki\config.toml`

所有字段使用 `camelCase`，未填写时自动取默认值：

```toml
# Prompt 集成策略: "managed-template" (默认) | "palette-only" | "disabled"
promptPolicy = "managed-template"

# 适配器白名单；省略时自动探测全部 Tier 1 宿主
# enabledAdapters = ["ghostty", "zsh", "prompt", "fastfetch", "neovim"]

# Coding Agent 目标清单（通过 `kiseki agent targets` 自动维护）
# agentTargets = ["claude-code", "opencode", "codex"]

# 全局纯产物模式（不改动任何宿主配置，适配 Nix / Home Manager）
renderOnly = false

# 是否注入可选的 `theme` / `themes` Shell 别名
shellAliases = false

# 锁定字体栈，防止切主题覆盖自定义字体
fontLocked = false

# macOS CoreText 相对 Windows 96 DPI 的字号缩放系数
dpiScale = 1.25

# 是否开启每日一次的自动更新提醒（可通过 `kiseki update mute|unmute` 切换）
autoUpdateCheck = false

# 自更新渠道: "stable" (默认) | "beta"
updateChannel = "stable"

# 额外扫描本地主题包的自定义目录列表
themeDirs = []

# 事务落盘持久性策略: "batch" (默认) | "full" | "none"
durability = "batch"

# 显示语言偏好: "auto" (默认) | "zh" | "en"
lang = "auto"

# 是否启用同屏独立的 `Kiseki Agent` 终端 Profile（`kiseki agent profile on|off`）
agentTerminalProfile = false

# 是否开启交互终端启动已选 Agent 时自动切换 Agent 配色（`kiseki agent switch on|off`）
agentAutoSwitch = false

# 是否启用 Pi Coding Agent 透明 HUD 扩展（`kiseki agent hud on|off`）
agentHud = false

# Prompt 工具链段覆盖（默认开启 Tier 1 语言/运行时 + Tier 2 nix-shell，完全默认时自动省略）
# [prompt]
# preset = "default"               # "default" (T1+T2) | "all" (T1+T2+T3) | "none"
# enable = ["docker", "kubectl"]   # 额外开启的 Tier 3 工具链
# disable = ["php"]                # 隐藏不需要的默认工具链

[gallery]
# 自定义社区市场 index.json URL 或本地文件路径列表（为空时使用官方源）
sources = []
# 可选：为 GitHub 归档下载追加加速代理前缀
# githubProxy = "https://your-proxy.example/"
# 索引本地缓存有效期（秒，默认 900 = 15 分钟）
cacheTtlSecs = 900
```

---

## 4. 目录布局（三根隔离）

| 根目录 | macOS / Linux 默认路径 | Windows 默认路径 | 存放内容 |
| :--- | :--- | :--- | :--- |
| **Config** | `~/.config/kiseki` | `%USERPROFILE%\.config\kiseki` | `config.toml`、`state.json`、`state.gen`、`generated/`、`preview/`、`vendor/share/zsh` |
| **Cache** | `~/.cache/kiseki` | `%LOCALAPPDATA%\kiseki\cache` | 字体扫描缓存 `fonts.json`、`font-catalog.json`、Gallery 索引缓存 |
| **Data** | `~/.local/share/kiseki` | `%LOCALAPPDATA%\kiseki\data` | `themes/official/`、`themes/community/`、`journal/` 事务快照 |

> 设置环境变量 `KISEKI_HOME=/path/to/dir` 可将 Config/Cache/Data 全部收敛到单一便携目录（`cache/` 与 `data/` 自动嵌套在其下）。

---

## 5. 环境变量速查

### 核心与网络

| 环境变量 | 说明 |
| :--- | :--- |
| `KISEKI_HOME` | 覆盖全部 Kiseki 根目录（便携模式 / 隔离测试） |
| `KISEKI_LANG` | 覆盖显示语言：`auto` / `zh` / `en` |
| `KISEKI_MIRROR` | 覆盖下载镜像区域：`cn`（EdgeOne 加速）或 `global`（Cloudflare R2） |
| `KISEKI_DL_BASE` | 指定自定义下载基址（多个用逗号分隔） |
| `KISEKI_CHANNEL` | 临时覆盖更新渠道：`stable` / `beta` |
| `KISEKI_VERSION` | 指定下载/更新的版本 Tag（例如 `v2.0.0-beta.4`） |
| `KISEKI_REPO` | 自定义 GitHub Release 回退仓库（`owner/repo`） |
| `KISEKI_GALLERY_SOURCE` | 临时覆盖社区市场索引 URL 或本地 JSON 路径 |
| `KISEKI_AUTO_FONTS` | 设为 `0` / `false` 可全局禁用安装社区主题时自动下载目录字体 |
| `KISEKI_FONT_DIR` | 覆盖字体安装目录 |
| `KISEKI_INSTALL_DIR` | 覆盖 Windows 私有 `vendor/bin` 根目录或自更新安装路径 |
| `KISEKI_NO_FETCH` | 设为 `1` 抑制自动触发 Fastfetch |
| `KISEKI_NO_UPDATE_CHECK` | 设为 `1` 禁用后台自动更新提示 |

### 宿主配置文件路径覆盖（进阶）

用于绿色版、多实例或非标准路径：
- **终端**：`KISEKI_GHOSTTY_CONFIG`、`KISEKI_WT_SETTINGS`、`KISEKI_KITTY_CONFIG`、`KISEKI_WEZTERM_CONFIG`、`KISEKI_ITERM2_DYNAMIC_PROFILE`、`KISEKI_ITERM2_PARENT_PROFILE`、`KISEKI_ALACRITTY_CONFIG`
- **Shell**：`KISEKI_ZSHRC`、`KISEKI_BASHRC`、`KISEKI_FISH_CONFIG`、`KISEKI_PWSH_PROFILE`
- **Tier 2 & Coding Agents**：`KISEKI_NVIM_COLORS_FILE`、`KISEKI_VIM_COLORS_FILE`、`KISEKI_HELIX_THEME_FILE`、`KISEKI_TMUX_CONF`、`KISEKI_ZELLIJ_THEME_FILE`、`KISEKI_BAT_THEME_FILE`、`KISEKI_BTOP_THEME_FILE`、`KISEKI_OPENCODE_THEME_FILE`、`KISEKI_CLAUDE_CODE_THEME_FILE`、`KISEKI_CODEX_THEME_FILE`、`KISEKI_PI_THEME_FILE`、`KISEKI_GEMINI_CLI_SETTINGS`、`KISEKI_CRUSH_THEME_FILE`、`KISEKI_AGY_SETTINGS`
