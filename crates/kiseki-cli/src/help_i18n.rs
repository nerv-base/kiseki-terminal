//! Runtime localization for `clap` `--help`, `--version`, and shell completions.
//!
//! Derive attributes on [`crate::Cli`] carry concise English descriptions by
//! default; when the resolved display language is Chinese (`Lang::Zh`),
//! [`localize_command`] overlays Chinese help copy onto the entire
//! `clap::Command` tree (every subcommand, nested subcommand, positional
//! argument, option flag, and built-in `-h/--help` & `-V/--version`) before
//! argument parsing so `kiseki --help`, `kiseki <subcmd> --help`, and
//! `kiseki completions <shell>` are completely localized with zero English
//! boilerplate leaking through.

use clap::{Arg, ArgAction, Command};
use kiseki_types::Lang;

/// Applies runtime localization to the `clap::Command` tree for `lang`.
pub fn localize_command(cmd: Command, lang: Lang) -> Command {
    match lang {
        Lang::En => cmd,
        Lang::Zh => localize_builtin_flags_zh(localize_root_zh(cmd), true),
    }
}

/// Replaces clap's auto-generated `-h, --help` (`Print help`) and
/// `-V, --version` (`Print version`) flags recursively across the entire tree.
fn localize_builtin_flags_zh(mut cmd: Command, is_root: bool) -> Command {
    cmd = cmd.disable_help_flag(true).arg(
        Arg::new("help")
            .short('h')
            .long("help")
            .action(ArgAction::Help)
            .display_order(1000)
            .help("显示帮助信息"),
    );
    if is_root && cmd.get_version().is_some() {
        cmd = cmd.disable_version_flag(true).arg(
            Arg::new("version")
                .short('V')
                .long("version")
                .action(ArgAction::Version)
                .display_order(1001)
                .help("显示版本信息"),
        );
    }
    cmd.mut_subcommands(|sub| localize_builtin_flags_zh(sub, false))
}

fn localize_root_zh(cmd: Command) -> Command {
    cmd.about("Kiseki Terminal — 终端生态统一视觉与沉浸式主题引擎 (https://kisekiterm.dev)")
        .after_help(
            "快速开始:\n  \
             kiseki init              一键初始化向导（选主题 + 回车即用）\n  \
             kiseki pick              交互式主题选择器与社区市场\n  \
             kiseki use nerv-eva      切换至指定主题\n  \
             kiseki doctor            诊断终端、字体、Shader 与配置冲突\n  \
             kiseki rollback          回滚到上一次快照\n\n\
             官网与文档: https://kisekiterm.dev",
        )
        .mut_arg("json", |a| a.help("以机器可读 JSON 格式输出"))
        .mut_arg("quiet", |a| a.help("静默模式（隐藏常规提示输出）"))
        .mut_arg("render_only", |a| {
            a.help("仅生成配置产物，绝不修改任何宿主配置文件")
        })
        .mut_arg("dry_run", |a| a.help("预览变更计划，不写入磁盘"))
        .mut_arg("lang", |a| {
            a.help("界面语言（auto | zh | en；也可通过 KISEKI_LANG 设置）")
        })
        .mut_subcommand("use", |sc| {
            sc.about("切换当前主题（按主题分类自动路由至终端槽或 Coding Agent 槽）")
                .mut_arg("theme", |a| a.help("主题 ID（例如 `nerv-eva`）"))
                .mut_arg("target", |a| {
                    a.help("显式覆盖目标槽位：`terminal`、`agent` 或 `all`（默认按 manifest.category 自动路由）")
                })
                .mut_arg("select", |a| {
                    a.help("切换 Agent 主题前重新打开交互式多选勾选框（空格勾选目标 Agent）")
                })
                .mut_arg("surface", |a| {
                    a.help("覆盖 Coding Agent 表面透底模式：`auto`、`transparent` 或 `solid`")
                })
                .mut_arg("profile", |a| {
                    a.help("覆盖渲染档位（static / eco / balanced / ultra / accessibility）")
                })
                .mut_arg("appearance", |a| {
                    a.help("外观模式：`auto`、`dark` 或 `light`")
                })
                .mut_arg("session", |a| {
                    a.help("尝试仅限当前会话切换（不支持的宿主将回退全局）")
                })
                .mut_arg("only", |a| a.help("仅挂载逗号分隔的适配器 ID"))
        })
        .mut_subcommand("pick", |sc| {
            sc.about("打开交互式主题选择器与社区市场（TUI）")
                .mut_arg("terminal", |a| a.help("默认仅筛选普通终端主题（含 universal）"))
                .mut_arg("agent", |a| a.help("默认仅筛选 Coding Agent 主题（含 universal）"))
        })
        .mut_subcommand("agent", |sc| {
            sc.about("管理 Coding Agent TUI 主题槽位、写入目标与表面透底模式")
                .mut_subcommand("targets", |c| {
                    c.about("探测本机已安装的 Coding Agent 并用空格多选要同步的目标")
                        .mut_arg("set", |a| {
                            a.help("非交互直接设置逗号分隔的目标 Agent ID（例如 `claude-code,opencode,codex`，或 `none` 清空）")
                        })
                })
                .mut_subcommand("surface", |c| {
                    c.about("设置 Coding Agent 表面模式（transparent 透出壁纸/Shader 或 solid 实心护眼）")
                        .mut_arg("mode", |a| {
                            a.help("表面模式：`auto`、`transparent` 或 `solid`")
                        })
                })
                .mut_subcommand("follow", |c| {
                    c.about("解除独立 Agent 主题，恢复自动跟随当前终端主题")
                })
                .mut_subcommand("profile", |c| {
                    c.about("开关同屏独立的 `Kiseki Agent` 终端 Profile（WT / iTerm2 / WezTerm / Kitty）")
                        .mut_arg("action", |a| {
                            a.help("操作：`on` 开启、`off` 关闭或 `status` 查看状态与产物路径（默认 status）")
                        })
                })
                .mut_subcommand("switch", |c| {
                    c.about("开关进入/退出 Coding Agent 时当前终端就地自动切换主题")
                        .mut_arg("action", |a| {
                            a.help("操作：`on` 开启、`off` 关闭或 `status` 查看当前状态与活跃会话（默认 status）")
                        })
                })
                .mut_subcommand("hud", |c| {
                    c.about("开关 Pi Coding Agent 可选透明 8-Bit 像素 HUD 扩展")
                        .mut_arg("action", |a| {
                            a.help("操作：`on` 开启、`off` 关闭或 `status` 查看状态与扩展路径（默认 status）")
                        })
                })
                .mut_subcommand("enter", |c| {
                    c.about("内部命令：进入 Coding Agent 会话并将当前终端就地切换为 Agent 主题")
                        .mut_arg("agent", |a| a.help("目标 Coding Agent 适配器 ID（例如 `pi`）"))
                        .mut_arg("pid", |a| a.help("宿主 Shell 进程 PID，用于多标签引用计数与崩溃恢复"))
                })
                .mut_subcommand("leave", |c| {
                    c.about("内部命令：退出 Coding Agent 会话并在最后一个会话结束时恢复终端主题")
                        .mut_arg("pid", |a| a.help("退出的宿主 Shell 进程 PID"))
                        .mut_arg("prune", |a| a.help("仅清理已失效的残留 PID 租约"))
                })
                .mut_subcommand("session-pids", |c| {
                    c.about("从标准输入读取会话租约并逐行输出进程 PID，供 Shell 检查会话状态")
                })
        })
        .mut_subcommand("status", |sc| sc.about("查看当前主题、环境与适配器状态"))
        .mut_subcommand("compose", |sc| {
            sc.about("按层混搭多个主题的配色、氛围、字体或覆盖项")
                .mut_arg("palette", |a| a.help("L1 配色层来源主题"))
                .mut_arg("syntax", |a| a.help("L2 语法高亮层来源主题"))
                .mut_arg("atmosphere", |a| a.help("L3 氛围/壁纸/Shader 层来源主题"))
                .mut_arg("typography", |a| a.help("L4 字体层来源主题"))
                .mut_arg("overrides", |a| a.help("L5 覆盖项层来源主题"))
                .mut_arg("prompt", |a| {
                    a.help("Prompt 集成：主题 ID、`palette-only` 或 `none`")
                })
                .mut_arg("reset", |a| a.help("清除所有按层混搭覆盖"))
        })
        .mut_subcommand("profile", |sc| {
            sc.about("查看当前主题支持的渲染档位，或切换渲染档位")
                .mut_arg("profile", |a| {
                    a.help("目标渲染档位（省略则展示当前档位与本主题支持的全部档位）")
                })
        })
        .mut_subcommand("live", |sc| {
            sc.about("开关动态 Shader（主题默认动态档 ↔ static）")
                .mut_arg("action", |a| {
                    a.help("操作：on | off | toggle，或直接指定渲染档位（默认 toggle）")
                })
        })
        .mut_subcommand("bg", |sc| {
            sc.about("调整壁纸透明度（0.0..1.0 / off / reset）")
                .mut_arg("value", |a| {
                    a.help("壁纸透明度：0.0..1.0、`off`（关闭）或 `reset`（恢复主题默认）")
                })
        })
        .mut_subcommand("font", |sc| {
            sc.about("覆盖终端字体栈或字号")
                .mut_arg("style", |a| {
                    a.help("字体目录 ID、字族名或 `reset`（配合 `--lock`/`--unlock` 时可省略）")
                })
                .mut_arg("size", |a| a.help("字号覆盖（pt）"))
                .mut_arg("lock", |a| a.help("锁定字体栈，切换主题时不再被覆盖"))
                .mut_arg("unlock", |a| a.help("解除字体锁定，允许主题接管字体栈"))
        })
        .mut_subcommand("prompt", |sc| {
            sc.about("管理 Prompt 集成策略与工具链段（bun、uv、rust、docker 等）")
                .mut_subcommand("status", |c| {
                    c.about("查看当前 Prompt 策略、预设与已开启的工具链")
                })
                .mut_subcommand("list", |c| {
                    c.about("列出全部内置工具链（Tier 1/2/3）、触发条件与本机探测状态")
                })
                .mut_subcommand("toolchains", |c| {
                    c.about("打开交互式多选框勾选 Prompt 工具链，或用 `--set` 直接指定")
                        .mut_arg("set", |a| {
                            a.help("非交互设置逗号分隔的工具链 ID 或分组（如 `rust,bun,uv,docker`、`default`、`all`、`none`）")
                        })
                })
                .mut_subcommand("enable", |c| {
                    c.about("开启一个或多个 Prompt 工具链或分组（如 `docker`、`kubectl`、`@tier3`、`@cloud`）")
                        .mut_arg("targets", |a| {
                            a.help("工具链 ID 或 `@group` 分组名（支持空格或逗号分隔）")
                        })
                })
                .mut_subcommand("disable", |c| {
                    c.about("关闭一个或多个 Prompt 工具链或分组")
                        .mut_arg("targets", |a| {
                            a.help("要关闭的工具链 ID 或 `@group` 分组名（支持空格或逗号分隔）")
                        })
                })
                .mut_subcommand("policy", |c| {
                    c.about("切换 Prompt 集成策略（`managed-template`、`palette-only` 或 `disabled`）")
                        .mut_arg("policy", |a| {
                            a.help("目标策略：`managed-template`、`palette-only` 或 `disabled`")
                        })
                })
                .mut_subcommand("reset", |c| {
                    c.about("重置 Prompt 工具链为内置默认集合（Tier 1 + Tier 2）")
                })
        })
        .mut_subcommand("init", |sc| {
            sc.about("一键初始化向导（环境探测、v1 迁移与宿主挂载）")
                .mut_arg("aliases", |a| a.help("启用可选的 `theme` / `themes` 短别名"))
                .mut_arg("non_interactive", |a| {
                    a.help("非交互/CI 模式：采用安全默认值，绝不覆盖已有 Prompt 配置")
                })
        })
        .mut_subcommand("doctor", |sc| {
            sc.about("诊断终端、字体、Shader 与配置冲突")
                .mut_arg("fix", |a| a.help("清理过期锁文件并恢复异常退出的预览会话"))
        })
        .mut_subcommand("rollback", |sc| {
            sc.about("回滚到历史事务快照")
                .mut_arg("tx_id", |a| a.help("事务 ID（默认回滚最近一次）"))
                .mut_arg("list", |a| a.help("列出已记录的事务快照，不执行回滚"))
        })
        .mut_subcommand("recover", |sc| {
            sc.about("安全逃生恢复：强制静态模式、关闭 Shader 并清理预览残留")
                .mut_arg("safe", |a| a.help("强制切换为 Static 纯静态安全模式"))
                .mut_arg("rollback", |a| a.help("恢复前先回滚最近一次事务快照"))
        })
        .mut_subcommand("theme", |sc| {
            sc.about("查看、校验、安装、更新或移除主题包（也支持 `kiseki theme [主题ID] info`）")
                .mut_subcommand("list", |c| c.about("列出内置、官方与社区主题"))
                .mut_subcommand("info", |c| {
                    c.about("查看主题详情、声明档位、视觉资源与 WCAG 对比度（支持 `theme [id] info`）")
                        .mut_arg("theme", |a| {
                            a.help("可选主题 ID（例如 `nerv-eva` 或 `@owner/id`；省略则查看当前生效主题）")
                        })
                        .mut_arg("no_preview", |a| {
                            a.help("禁用终端内实机截图预览（也可设置 `KISEKI_NO_PREVIEW=1`）")
                        })
                })
                .mut_subcommand("init", |c| {
                    c.about("生成可通过 `theme validate` 的社区主题包脚手架")
                        .mut_arg("id", |a| {
                            a.help("主题 ID（kebab-case，例如 `tokyo-midnight`）")
                        })
                        .mut_arg("dir", |a| a.help("输出目录（默认为 `./<id>`）"))
                        .mut_arg("name", |a| a.help("主题显示名称"))
                        .mut_arg("author", |a| {
                            a.help("写入 manifest.json / LICENSE / CREDITS.md 的作者名")
                        })
                        .mut_arg("appearance", |a| a.help("明暗外观（`dark` 或 `light`）"))
                        .mut_arg("category", |a| {
                            a.help("主题分类（`terminal`、`agent` 或 `universal`）")
                        })
                        .mut_arg("tuned_for", |a| {
                            a.help("逗号分隔的专项调优 Coding Agent ID（例如 `claude-code,opencode,codex`）")
                        })
                        .mut_arg("with_shader", |a| {
                            a.help("包含 GLSL + HLSL 动态 Shader 起步模板")
                        })
                        .mut_arg("force", |a| a.help("覆盖已有非空目录"))
                })
                .mut_subcommand("import", |c| {
                    c.about("从单 Agent 主题文件（Claude Code / OpenCode / .tmTheme）一键升维导入为标准 Kiseki 主题包")
                        .mut_arg("from", |a| {
                            a.help("源格式：`claude-code`、`opencode` 或 `tmtheme`")
                        })
                        .mut_arg("path", |a| a.help("源主题文件路径"))
                        .mut_arg("id", |a| a.help("自定义生成主题 ID（kebab-case，默认取自源名称）"))
                        .mut_arg("dir", |a| a.help("输出目录（默认为 `./<id>`）"))
                        .mut_arg("name", |a| a.help("自定义主题显示名称"))
                        .mut_arg("author", |a| {
                            a.help("写入 manifest.json / LICENSE / CREDITS.md 的作者名")
                        })
                        .mut_arg("category", |a| {
                            a.help("目标主题分类（`agent`、`universal` 或 `terminal`，默认 `agent`）")
                        })
                        .mut_arg("force", |a| a.help("覆盖已有非空目录"))
                })
                .mut_subcommand("validate", |c| {
                    c.about("校验主题包目录（Schema + 安全白名单 + naga + WCAG）")
                        .mut_arg("path", |a| a.help("待校验的主题包目录路径"))
                })
                .mut_subcommand("install", |c| {
                    c.about("从本地目录、`.tar.gz` 归档、市场 ID（`@owner/id` 或短 ID）或 `github:owner/repo` 安装主题")
                        .mut_arg("target", |a| {
                            a.help("本地路径、`.tar.gz` 归档、市场 ID（`@owner/id` 或短 ID）或 `github:owner/repo[@ref][#subpath]`")
                        })
                        .mut_arg("force", |a| a.help("强制覆盖已安装的同名主题"))
                        .mut_arg("local", |a| a.help("严格按本地目录或归档处理目标"))
                        .mut_arg("gallery", |a| a.help("严格按 Kiseki Gallery 市场 ID（`@owner/id` 或短 ID）处理目标"))
                        .mut_arg("no_fonts", |a| a.help("跳过自动下载并安装该主题声明的缺失目录字体"))
                })
                .mut_subcommand("update", |c| {
                    c.about("更新单个或全部从 Kiseki Gallery 安装的社区主题")
                        .mut_arg("theme", |a| {
                            a.help("可选的主题 ID（省略或配合 `--all` 检查全部已安装的社区主题）")
                        })
                        .mut_arg("all", |a| a.help("检查并更新全部已安装的社区主题"))
                })
                .mut_subcommand("remove", |c| {
                    c.about("移除已安装的社区主题")
                        .mut_arg("theme", |a| a.help("要移除的社区主题 ID"))
                })
        })
        .mut_subcommand("gallery", |sc| {
            sc.about("浏览、搜索与刷新 Kiseki Gallery 社区主题市场")
                .mut_subcommand("search", |c| {
                    c.about("搜索并按热度/下载/Star 排序社区主题")
                        .mut_arg("query", |a| {
                            a.help("可选搜索词（匹配 ID、名称、中英文简介、标签、作者、仓库）")
                        })
                        .mut_arg("sort", |a| {
                            a.help("排序方式：trending | downloads | stars | updated | newest")
                        })
                        .mut_arg("dark", |a| a.help("仅显示暗色主题"))
                        .mut_arg("light", |a| a.help("仅显示浅色主题"))
                        .mut_arg("category", |a| {
                            a.help("按主题分类筛选：`terminal`、`agent` 或 `universal`")
                        })
                        .mut_arg("tuned_for", |a| {
                            a.help("按专项调优的 Coding Agent 筛选（例如 `claude-code`、`opencode`、`codex`）")
                        })
                        .mut_arg("shader", |a| a.help("仅显示包含动态 Shader 的主题"))
                        .mut_arg("wallpaper", |a| a.help("仅显示包含壁纸的主题"))
                        .mut_arg("tag", |a| a.help("按精确标签筛选"))
                        .mut_arg("refresh", |a| a.help("忽略本地缓存并刷新最新索引"))
                })
                .mut_subcommand("info", |c| {
                    c.about("查看社区主题详情、能力披露、热度指标与更新日志")
                        .mut_arg("id", |a| a.help("主题 ID（`@owner/id`，无重名冲突时可简写短 ID）"))
                        .mut_arg("refresh", |a| a.help("查询前强制刷新本地缓存"))
                        .mut_arg("no_preview", |a| {
                            a.help("禁用终端内实机截图预览（也可设置 `KISEKI_NO_PREVIEW=1`）")
                        })
                })
                .mut_subcommand("refresh", |c| c.about("立即刷新本地缓存的社区主题索引"))
                .mut_subcommand("sources", |c| c.about("查看当前启用的社区主题索引源"))
        })
        .mut_subcommand("fonts", |sc| {
            sc.about("检查或安装主题推荐字体")
                .mut_subcommand("status", |c| c.about("查看字体可用性和字体目录匹配结果"))
                .mut_subcommand("list", |c| {
                    c.about("列出全部已收录的核心与社区开源字体目录")
                        .mut_arg("refresh", |a| a.help("忽略本地缓存并拉取最新远程字体目录"))
                })
                .mut_subcommand("install", |c| {
                    c.about("并行下载并安装推荐字体（theme | all | <font-id>）")
                        .mut_arg("target", |a| {
                            a.help("安装目标：theme（当前主题所需字体）、all（全部 4 套核心字体）或任意字体目录 ID")
                        })
                        .mut_arg("version", |a| {
                            a.help("指定发布标签（默认当前版本或最新 v2 版本）")
                        })
                        .mut_arg("force", |a| a.help("强制重新下载并覆盖已安装字体"))
                        .mut_arg("concurrency", |a| a.help("最大并行下载数（1-16，默认 8）"))
                        .mut_arg("mirror", |a| a.help("优先镜像区域（cn 或 global）"))
                        .mut_arg("dl_base", |a| a.help("自定义镜像源 URL"))
                        .mut_arg("repo", |a| a.help("GitHub 仓库（回退源）"))
                        .mut_arg("manifest", |a| a.help("使用本地 deps.tsv 清单文件"))
                        .mut_arg("checksums", |a| a.help("使用本地 checksums.txt 校验文件"))
                })
        })
        .mut_subcommand("deps", |sc| {
            sc.about("检查或安装主题依赖、版本及修复方式")
                .mut_subcommand("install", |c| {
                    c.about("并行下载并安装外部工具（Oh My Posh、Fastfetch、bat、fzf、zoxide）与推荐字体")
                        .mut_arg("version", |a| {
                            a.help("指定发布标签（默认当前版本或最新 v2 版本；也可通过 KISEKI_VERSION 设置）")
                        })
                        .mut_arg("skip_fonts", |a| a.help("跳过所有字体下载，仅安装命令行工具"))
                        .mut_arg("only_fonts", |a| a.help("仅安装字体，跳过命令行工具"))
                        .mut_arg("only_tools", |a| a.help("仅安装命令行工具，跳过字体"))
                        .mut_arg("fonts", |a| {
                            a.help("仅安装指定字体 ID（可重复，例如 --font maple-mono-nf-cn）")
                        })
                        .mut_arg("force", |a| a.help("强制重新下载并覆盖已安装的依赖"))
                        .mut_arg("concurrency", |a| a.help("最大并行下载数（1-16，默认 8）"))
                        .mut_arg("mirror", |a| {
                            a.help("优先镜像区域（cn 或 global；也可通过 KISEKI_MIRROR 设置）")
                        })
                        .mut_arg("dl_base", |a| {
                            a.help("自定义镜像源 URL（支持逗号分隔多个镜像；也可通过 KISEKI_DL_BASE 设置）")
                        })
                        .mut_arg("repo", |a| {
                            a.help("GitHub 仓库（回退源；也可通过 KISEKI_REPO 设置）")
                        })
                        .mut_arg("manifest", |a| a.help("使用本地 deps.tsv 清单文件"))
                        .mut_arg("checksums", |a| a.help("使用本地 checksums.txt 校验文件"))
                        .mut_arg("save_lang", |a| a.help("将当前选择的界面语言写入 config.toml"))
                })
        })
        .mut_subcommand("migrate", |sc| {
            sc.about("探测并迁移 v1 旧版安装")
                .mut_arg("apply", |a| a.help("执行迁移计划（始终先完整只读备份）"))
        })
        .mut_subcommand("update", |sc| {
            sc.about("检查并自更新 Kiseki 主程序，或管理更新渠道（stable / beta）")
                .mut_arg("check", |a| a.help("仅检查是否有新版本，不下载归档也不修改文件"))
                .mut_arg("channel", |a| {
                    a.help("本次临时指定更新渠道（stable | beta；也可通过 KISEKI_CHANNEL 设置）")
                })
                .mut_arg("prerelease", |a| a.help("本次临时使用 beta 预发布渠道（等价 `--channel beta`）"))
                .mut_arg("version", |a| {
                    a.help("安装指定发布标签（例如 `v2.0.0-beta.2`；也可通过 KISEKI_VERSION 设置）")
                })
                .mut_arg("force", |a| a.help("强制重装当前版本，或允许向更旧 `--version` 降级"))
                .mut_arg("skip_deps", |a| a.help("更新后跳过同步 vendored 外部工具（Oh My Posh、Fastfetch、bat、fzf、zoxide）"))
                .mut_arg("with_fonts", |a| a.help("更新后一并检查并同步 4 族主题字体"))
                .mut_arg("no_refresh", |a| a.help("更新后跳过自动刷新内置官方主题与 generated/ 产物"))
                .mut_arg("mirror", |a| {
                    a.help("优先镜像区域（cn 或 global；也可通过 KISEKI_MIRROR 设置）")
                })
                .mut_arg("dl_base", |a| {
                    a.help("自定义镜像源 URL（支持逗号分隔；也可通过 KISEKI_DL_BASE 设置）")
                })
                .mut_arg("repo", |a| a.help("GitHub 仓库（回退源；也可通过 KISEKI_REPO 设置）"))
                .mut_subcommand("check", |c| {
                    c.about("仅检查可用更新，不修改任何本地文件")
                        .mut_arg("channel", |a| {
                            a.help("本次检查使用的更新渠道（stable | beta；也可通过 KISEKI_CHANNEL 设置）")
                        })
                        .mut_arg("prerelease", |a| a.help("本次检查包含 beta 预发布版本"))
                        .mut_arg("mirror", |a| {
                            a.help("优先镜像区域（cn 或 global；也可通过 KISEKI_MIRROR 设置）")
                        })
                        .mut_arg("dl_base", |a| {
                            a.help("自定义镜像源 URL（支持逗号分隔；也可通过 KISEKI_DL_BASE 设置）")
                        })
                        .mut_arg("repo", |a| a.help("GitHub 仓库（回退源；也可通过 KISEKI_REPO 设置）"))
                })
                .mut_subcommand("channel", |c| {
                    c.about("查看或持久切换更新渠道（stable 正式版 | beta 测试版）")
                        .mut_arg("channel", |a| {
                            a.help("目标更新渠道：stable | beta（省略则查看当前渠道与安装来源）")
                        })
                        .mut_arg("apply", |a| a.help("切换渠道后立即执行检查与更新"))
                        .mut_arg("force", |a| a.help("配合 `--apply` 使用：允许从更高测试版回退至正式版"))
                        .mut_arg("mirror", |a| {
                            a.help("优先镜像区域（cn 或 global；也可通过 KISEKI_MIRROR 设置）")
                        })
                        .mut_arg("dl_base", |a| {
                            a.help("自定义镜像源 URL（支持逗号分隔；也可通过 KISEKI_DL_BASE 设置）")
                        })
                        .mut_arg("repo", |a| a.help("GitHub 仓库（回退源；也可通过 KISEKI_REPO 设置）"))
                })
                .mut_subcommand("mute", |c| {
                    c.about("关闭自动更新提醒（设置 config.toml 中 autoUpdateCheck = false）")
                })
                .mut_subcommand("unmute", |c| {
                    c.about("开启自动更新提醒（设置 config.toml 中 autoUpdateCheck = true）")
                })
        })
        .mut_subcommand("_post-update", |sc| {
            sc.about("内部更新后刷新命令（重新物化内置官方主题与编译产物）")
        })
        .mut_subcommand("uninstall", |sc| {
            sc.about("撤销所有宿主挂载（加 --purge 彻底清理）")
                .mut_arg("purge", |a| a.help("同时删除本地主题包、状态与事务日志"))
        })
        .mut_subcommand("shell-init", |sc| {
            sc.about("输出零 fork Shell 初始化脚本")
                .mut_arg("shell", |a| a.help("目标 Shell：zsh | bash | fish | pwsh"))
        })
        .mut_subcommand("completions", |sc| {
            sc.about("输出 Shell 自动补全脚本")
                .mut_arg("shell", |a| {
                    a.help("目标 Shell：bash | zsh | fish | powershell | elvish")
                })
        })
        .mut_subcommand("fetch", |sc| sc.about("使用当前主题配置运行 Fastfetch"))
}

#[cfg(test)]
mod tests {
    use clap::{Command, CommandFactory};
    use kiseki_types::Lang;

    use super::localize_command;
    use crate::Cli;

    fn has_cjk(text: &str) -> bool {
        text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    fn assert_zh_tree_complete(cmd: &mut Command, path: &str, is_root: bool) {
        let about = cmd.get_about().map(|s| s.to_string()).unwrap_or_default();
        assert!(
            has_cjk(&about),
            "command `{path}` is missing Chinese about text: {about:?}"
        );

        for arg in cmd.get_arguments() {
            if arg.is_hide_set() {
                continue;
            }
            let help = arg.get_help().map(|s| s.to_string()).unwrap_or_default();
            assert!(
                has_cjk(&help),
                "command `{path}` arg `{}` is missing Chinese help text: {help:?}",
                arg.get_id()
            );
        }

        let rendered = cmd.render_long_help().to_string();
        assert!(
            rendered.contains("显示帮助信息"),
            "command `{path}` help missing Chinese `-h, --help`:\n{rendered}"
        );
        assert!(
            !rendered.contains("Print help"),
            "command `{path}` leaked English `Print help`:\n{rendered}"
        );
        if is_root {
            assert!(
                rendered.contains("显示版本信息"),
                "root help missing Chinese `-V, --version`:\n{rendered}"
            );
            assert!(
                !rendered.contains("Print version"),
                "root help leaked English `Print version`:\n{rendered}"
            );
        }

        for sub in cmd.get_subcommands_mut() {
            let sub_path = format!("{path} {}", sub.get_name());
            assert_zh_tree_complete(sub, &sub_path, false);
        }
    }

    fn assert_en_tree_complete(cmd: &mut Command, path: &str) {
        let about = cmd.get_about().map(|s| s.to_string()).unwrap_or_default();
        assert!(
            !about.trim().is_empty(),
            "command `{path}` is missing English about text"
        );
        for arg in cmd.get_arguments() {
            if arg.is_hide_set() {
                continue;
            }
            let help = arg.get_help().map(|s| s.to_string()).unwrap_or_default();
            assert!(
                !help.trim().is_empty(),
                "command `{path}` arg `{}` is missing English help text",
                arg.get_id()
            );
        }
        for sub in cmd.get_subcommands_mut() {
            let sub_path = format!("{path} {}", sub.get_name());
            assert_en_tree_complete(sub, &sub_path);
        }
    }

    #[test]
    fn localized_commands_pass_clap_debug_assert() {
        localize_command(Cli::command(), Lang::En).debug_assert();
        localize_command(Cli::command(), Lang::Zh).debug_assert();
    }

    #[test]
    fn zh_every_command_and_argument_has_chinese_help() {
        let mut root = localize_command(Cli::command(), Lang::Zh);
        assert_zh_tree_complete(&mut root, "kiseki", true);
    }

    #[test]
    fn en_every_command_and_argument_has_english_help() {
        let mut root = localize_command(Cli::command(), Lang::En);
        assert_en_tree_complete(&mut root, "kiseki");
        let rendered = root.render_long_help().to_string();
        assert!(rendered.contains("Print help"), "{rendered}");
        assert!(rendered.contains("Print version"), "{rendered}");
    }
}
