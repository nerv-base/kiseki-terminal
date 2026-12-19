//! Human-readable CLI output, layout, colors, and bilingual (`zh` / `en`) copy.
//!
//! Zero Nerd Font dependency: all indicators, rules, swatches and mini-logos
//! use standard Unicode characters with graceful degradation under `NO_COLOR`,
//! `TERM=dumb`, `--quiet`, or non-TTY stdout.

use std::collections::BTreeSet;
use std::io::{IsTerminal, Write};

use kiseki_adapters::DetectionReport;
use kiseki_compiler::ArtifactMap;
use kiseki_gallery::{
    GalleryPalettePreview, GallerySort, GalleryTheme, GalleryThemeUpdateNotes, UpdateOutcome,
};
use kiseki_pkg::{MigrationPlan, MigrationReport, ThemeEntry, ThemeSource, ThemeValidation};
use kiseki_platform::{
    deps::{Summary, ToolProbe, ToolStatus},
    FontStatus, KisekiPaths,
};
use kiseki_schema::{AgentTokenSurfaceMode, ContrastReport, ResolvedTheme};
use kiseki_state::{AgentSlotMode, Config, State, UpdateChannel};
use kiseki_tui::{
    detect_color_mode, render_mini_cli_logo, rgb_to_ansi256, ThemeSwatch, TuiColorMode,
};
use kiseki_tx::{DoctorCheckStatus, DoctorReport, RollbackReport, TargetStatus, TransactionReport};
use kiseki_types::{
    AgentSurfaceMode, Diagnostic, DiagnosticSeverity, EnvContext, Lang, PromptPolicy,
    PromptToolchain, PromptToolchainConfig, RenderingProfile, ThemeCategory, ToolchainTier,
};

/// CLI presentation renderer.
#[derive(Debug, Clone, Copy)]
pub struct Ui {
    color: bool,
    color_mode: TuiColorMode,
    quiet: bool,
    lang: Lang,
}

impl Ui {
    /// Detects color support and honors `NO_COLOR` / `TERM=dumb` / `--quiet`.
    pub fn new(quiet: bool) -> Self {
        Self::with_lang(quiet, Lang::Zh)
    }

    /// Creates a renderer configured for `lang`.
    pub fn with_lang(quiet: bool, lang: Lang) -> Self {
        let detected = detect_color_mode();
        let color = !quiet && std::io::stdout().is_terminal() && detected != TuiColorMode::Plain;
        let color_mode = if color { detected } else { TuiColorMode::Plain };
        Self {
            color,
            color_mode,
            quiet,
            lang,
        }
    }

    pub fn quiet(&self) -> bool {
        self.quiet
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn paint_rgb(&self, rgb: (u8, u8, u8), text: &str, bold: bool) -> String {
        match self.color_mode {
            TuiColorMode::TrueColor => {
                let prefix = if bold { "1;" } else { "" };
                format!(
                    "\x1b[{prefix}38;2;{};{};{}m{text}\x1b[0m",
                    rgb.0, rgb.1, rgb.2
                )
            }
            TuiColorMode::Ansi256 => {
                let prefix = if bold { "1;" } else { "" };
                let idx = rgb_to_ansi256(rgb.0, rgb.1, rgb.2);
                format!("\x1b[{prefix}38;5;{idx}m{text}\x1b[0m")
            }
            TuiColorMode::Plain => text.to_string(),
        }
    }

    fn brand(&self, text: &str) -> String {
        self.paint_rgb((255, 130, 184), text, true)
    }

    fn accent(&self, text: &str) -> String {
        self.paint_rgb((102, 240, 255), text, true)
    }

    fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    fn green(&self, text: &str) -> String {
        self.paint("1;32", text)
    }

    fn yellow(&self, text: &str) -> String {
        self.paint("1;33", text)
    }

    fn red(&self, text: &str) -> String {
        self.paint("1;31", text)
    }

    fn cyan(&self, text: &str) -> String {
        self.paint("1;36", text)
    }

    fn swatch_strip(&self, swatch: &ThemeSwatch) -> String {
        if !self.color {
            return String::new();
        }
        format!(
            "{}{}{}{}{}",
            self.paint_rgb(swatch.accent, "██", false),
            self.paint_rgb(swatch.secondary, "██", false),
            self.paint_rgb(swatch.tertiary, "██", false),
            self.paint_rgb(swatch.star, "██", false),
            self.paint_rgb(swatch.dot_green, "██", false),
        )
    }

    /// Compact 8-bit window logo + brand header shown by `init` and `status`.
    pub fn banner(&self, swatch: Option<&ThemeSwatch>) {
        if self.quiet {
            return;
        }
        let s = swatch.copied().unwrap_or_default();
        let logo = render_mini_cli_logo(&s, self.color);
        let strip = self.swatch_strip(&s);
        let url_line = if strip.is_empty() {
            self.dim("https://kisekiterm.dev")
        } else {
            format!("{strip}  {}", self.dim("https://kisekiterm.dev"))
        };
        let tagline = self.lang.pick(
            "终端生态统一视觉引擎 · Universal Theming Engine",
            "Universal Anime Terminal Theming Engine",
        );
        let right = [
            String::new(),
            format!(
                "{}  {}",
                self.paint_rgb(s.accent, "KISEKI TERMINAL", true),
                self.dim(concat!("v", env!("CARGO_PKG_VERSION")))
            ),
            self.dim(tagline),
            url_line,
            String::new(),
        ];
        println!();
        for (l, r) in logo.iter().zip(right.iter()) {
            if r.is_empty() {
                println!("  {l}");
            } else {
                println!("  {l}   {r}");
            }
        }
        println!();
    }

    pub fn header(&self, title: &str) {
        if self.quiet {
            return;
        }
        println!();
        println!("{} {}", self.accent("▸"), self.cyan(title));
        println!("  {}", self.dim(&"─".repeat(48)));
    }

    pub fn success(&self, message: &str) {
        if !self.quiet {
            println!("{} {}", self.green("✓"), message);
        }
    }

    pub fn info(&self, message: &str) {
        if !self.quiet {
            println!("{} {}", self.cyan("·"), message);
        }
    }

    pub fn warn(&self, message: &str) {
        if !self.quiet {
            eprintln!("{} {}", self.yellow("!"), message);
        }
    }

    pub fn error(&self, message: &str) {
        let _ = writeln!(std::io::stderr(), "{} {}", self.red("✗"), message);
    }

    pub fn kv(&self, key: &str, value: &str) {
        if self.quiet {
            return;
        }
        let width = self.lang.pick(16, 20);
        let padded = pad_display_width(key, width);
        println!("  {} {}", self.dim(&padded), value);
    }

    pub fn bullet(&self, text: &str) {
        if self.quiet {
            return;
        }
        println!("  {} {}", self.dim("•"), text);
    }

    pub fn code_line(&self, text: &str) {
        if self.quiet {
            return;
        }
        println!("  {}", self.dim(text));
    }

    /// Compact single-line switch banner shown above Fastfetch after clearing
    /// the terminal in an interactive TTY switch.
    pub fn use_banner(&self, theme: &ResolvedTheme, subtitle: Option<&str>) {
        if self.quiet {
            return;
        }
        let swatch = swatch_from_resolved(theme);
        let sub = subtitle
            .filter(|s| !s.is_empty())
            .map(|s| format!("  {}", self.dim(s)))
            .unwrap_or_default();
        let verb = self.lang.pick("已切换至", "Switched to");
        println!(
            "{} {verb} {} {}  {}{sub}",
            self.paint_rgb(swatch.accent, "✦", true),
            self.paint_rgb(swatch.accent, theme.name_for(self.lang), true),
            self.dim(&format!(
                "({} · {})",
                theme.id,
                profile_label_for(theme.profile, self.lang)
            )),
            self.swatch_strip(&swatch)
        );
    }

    // ---------------------------------------------------------------- use
    pub fn use_report(&self, report: &TransactionReport, theme: &ResolvedTheme, dry_run: bool) {
        if self.quiet {
            return;
        }
        let swatch = swatch_from_resolved(theme);
        let partial = report.has_blocking_targets();
        let verb = if dry_run {
            self.lang
                .pick("预览变更（未写入）", "Dry-run preview (not written)")
        } else if partial {
            self.lang.pick("部分目标已应用", "Partially applied")
        } else {
            self.lang.pick("已切换至", "Switched to")
        };
        println!();
        println!(
            "{} {} {} {}  {}",
            if partial {
                self.yellow("!")
            } else {
                self.green("✓")
            },
            verb,
            self.paint_rgb(swatch.accent, theme.name_for(self.lang), true),
            self.dim(&format!(
                "({} · {} · gen {})",
                theme.id,
                profile_label_for(theme.profile, self.lang),
                report.state.generation
            )),
            self.swatch_strip(&swatch)
        );
        self.print_targets(report, None);
        self.print_reloads(report);
        let warnings = report
            .diagnostics
            .items
            .iter()
            .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Warning)
            .count();
        if warnings > 0 {
            let msg = match self.lang {
                Lang::Zh => format!("有 {warnings} 条提醒，运行 `kiseki doctor` 查看详情"),
                Lang::En => format!("{warnings} warning(s) — run `kiseki doctor` for details"),
            };
            self.warn(&msg);
        }
        if !dry_run {
            let snapshot_path = report.journal_dir.join(&report.tx_id);
            let line = match self.lang {
                Lang::Zh => format!(
                    "回滚快照: {}（随时可 `kiseki rollback`）",
                    shorten_home(&snapshot_path)
                ),
                Lang::En => format!(
                    "Rollback snapshot: {} (run `kiseki rollback` anytime)",
                    shorten_home(&snapshot_path)
                ),
            };
            println!("  {}", self.dim(&line));
        }
    }

    /// Report for switching the Coding Agent theme slot (`kiseki use <agent-theme>`).
    pub fn agent_use_report(
        &self,
        report: &TransactionReport,
        theme: &ResolvedTheme,
        targets: &[String],
        dry_run: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let swatch = swatch_from_resolved(theme);
        let verb = if dry_run {
            lang.pick(
                "预览 Coding Agent 主题变更（未写入）",
                "Dry-run Coding Agent preview (not written)",
            )
        } else {
            lang.pick(
                "已切换 Coding Agent 主题至",
                "Switched Coding Agent theme to",
            )
        };
        println!();
        println!(
            "{} {} {} {}  {}",
            self.green("✓"),
            verb,
            self.paint_rgb(swatch.accent, theme.name_for(lang), true),
            self.dim(&format!(
                "({} · {} · surface={} · gen {})",
                theme.id,
                theme.category.short_badge(),
                theme.effective_agent_surface.as_str(),
                report.state.generation
            )),
            self.swatch_strip(&swatch)
        );
        if targets.is_empty() {
            self.info(lang.pick(
                "当前未勾选宿主 Agent，已仅更新 generated/agents/*（运行 `kiseki agent targets` 选择目标 Agent）",
                "No host Coding Agents selected — updated generated/agents/* only (run `kiseki agent targets` to pick targets)",
            ));
        }
        self.print_targets(report, None);
        self.print_reloads(report);
        if !dry_run {
            let snapshot_path = report.journal_dir.join(&report.tx_id);
            let line = match lang {
                Lang::Zh => format!(
                    "回滚快照: {}（随时可 `kiseki rollback`）",
                    shorten_home(&snapshot_path)
                ),
                Lang::En => format!(
                    "Rollback snapshot: {} (run `kiseki rollback` anytime)",
                    shorten_home(&snapshot_path)
                ),
            };
            println!("  {}", self.dim(&line));
        }
    }

    /// Displays configured & detected Coding Agent targets (`kiseki agent targets`).
    pub fn agent_targets_status(
        &self,
        configured: Option<&[String]>,
        detected: &[(String, DetectionReport)],
        updated: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        self.header(lang.pick("Coding Agent 目标管理", "Coding Agent Targets"));
        let configured_set: BTreeSet<&str> = configured
            .unwrap_or(&[])
            .iter()
            .map(String::as_str)
            .collect();
        for (id, report) in detected {
            let checked = configured_set.contains(id.as_str());
            let box_mark = if checked {
                self.green("[✓]")
            } else {
                self.dim("[ ]")
            };
            let detect_label = if report.installed {
                self.green(lang.pick("已探测", "detected"))
            } else {
                self.dim(lang.pick("未安装", "not detected"))
            };
            let path = report
                .config_path
                .as_deref()
                .map(shorten_home)
                .unwrap_or_else(|| "—".to_string());
            println!(
                "  {box_mark} {:<14} {}  {}",
                id,
                pad_display_width(&detect_label, 12),
                self.dim(&path)
            );
        }
        println!();
        if updated {
            let list = configured
                .filter(|items| !items.is_empty())
                .map(|items| items.join(", "))
                .unwrap_or_else(|| {
                    lang.pick(
                        "无（仅输出 generated/agents/*）",
                        "none (generated/agents/* only)",
                    )
                    .to_string()
                });
            let msg = match lang {
                Lang::Zh => format!("已保存目标 Coding Agent：{list}"),
                Lang::En => format!("Saved Coding Agent targets: {list}"),
            };
            self.success(&msg);
        } else {
            self.info(lang.pick(
                "运行 `kiseki agent targets`（交互终端）或 `kiseki agent targets --set claude-code,opencode,codex` 调整目标",
                "Run `kiseki agent targets` in a TTY or `kiseki agent targets --set claude-code,opencode,codex` to update targets",
            ));
        }
    }

    // ------------------------------------------------------------- status
    #[allow(clippy::too_many_arguments)]
    pub fn status(
        &self,
        state: Option<&State>,
        config: &Config,
        env: &EnvContext,
        theme: Option<&ResolvedTheme>,
        agent_theme: Option<&ResolvedTheme>,
        artifacts: Option<&ArtifactMap>,
        adapters: &[(String, DetectionReport)],
        paths: &KisekiPaths,
        deps: &Summary,
        cached_update: Option<&crate::self_update::CachedUpdateNotice>,
    ) {
        let lang = self.lang;
        let swatch = theme.map(swatch_from_resolved);
        self.banner(swatch.as_ref());

        self.header(lang.pick("当前状态", "Current Status"));
        match state {
            Some(state) => {
                if let Some(theme) = theme {
                    self.kv(
                        lang.pick("主题", "Theme"),
                        &format!(
                            "{} {}",
                            self.brand(theme.name_for(lang)),
                            self.dim(&format!(
                                "({}, {})",
                                state.active_theme,
                                appearance_label_for(theme.appearance, lang)
                            ))
                        ),
                    );
                } else {
                    self.kv(lang.pick("主题", "Theme"), state.active_theme.as_str());
                }
                let profile_display = match theme.and_then(ResolvedTheme::profile_fallback) {
                    Some((requested, effective)) => match lang {
                        Lang::Zh => format!(
                            "{}  {}",
                            profile_label_for(effective, lang),
                            self.yellow(&format!(
                                "（偏好 {} 未声明，已自动回退）",
                                requested.as_str()
                            ))
                        ),
                        Lang::En => format!(
                            "{}  {}",
                            profile_label_for(effective, lang),
                            self.yellow(&format!(
                                "(requested {} not declared; fell back)",
                                requested.as_str()
                            ))
                        ),
                    },
                    None => profile_label_for(state.rendering.profile, lang).to_string(),
                };
                self.kv(lang.pick("渲染档位", "Render Profile"), &profile_display);
                if let Some(theme) = theme {
                    let supported = self.format_profile_strip(
                        &theme.available_profiles(),
                        theme.default_profile,
                        Some(theme.profile),
                    );
                    self.kv(lang.pick("本主题档位", "Theme Profiles"), &supported);
                }
                self.kv(
                    lang.pick("壁纸透明度", "Wallpaper Opacity"),
                    &state
                        .rendering
                        .bg_opacity_override
                        .map(|value| match lang {
                            Lang::Zh => format!("{value:.2} (手动覆盖)"),
                            Lang::En => format!("{value:.2} (override)"),
                        })
                        .unwrap_or_else(|| lang.pick("跟随主题默认", "Theme default").to_string()),
                );
                self.kv(
                    lang.pick("同步版本", "Sync Generation"),
                    &format!("gen {}", state.generation),
                );
                if state.has_composition() {
                    self.kv(
                        lang.pick("按层混搭", "Composition"),
                        &format!(
                            "palette={} · atmosphere={} · typography={}",
                            state
                                .composition
                                .palette
                                .as_ref()
                                .map(|id| id.as_str())
                                .unwrap_or("base"),
                            state
                                .composition
                                .atmosphere
                                .as_ref()
                                .map(|id| id.as_str())
                                .unwrap_or("base"),
                            state
                                .composition
                                .typography
                                .as_ref()
                                .map(|id| id.as_str())
                                .unwrap_or("base"),
                        ),
                    );
                }
                // Coding Agent slot summary (RFC-0007)
                let agent_id = state.agent.effective_theme(&state.active_theme);
                let agent_theme_line = match state.agent.mode {
                    AgentSlotMode::Follow => match lang {
                        Lang::Zh => format!(
                            "{} {}",
                            lang.pick("跟随终端主题", "following terminal"),
                            self.dim(&format!("({agent_id})"))
                        ),
                        Lang::En => {
                            format!("following terminal {}", self.dim(&format!("({agent_id})")))
                        }
                    },
                    AgentSlotMode::Independent => {
                        if let Some(resolved) = agent_theme {
                            format!(
                                "{} {}",
                                self.accent(resolved.name_for(lang)),
                                self.dim(&format!(
                                    "({}, {}, {})",
                                    resolved.id,
                                    appearance_label_for(resolved.appearance, lang),
                                    lang.pick("独立", "independent")
                                ))
                            )
                        } else {
                            format!(
                                "{} {}",
                                agent_id,
                                self.dim(lang.pick("(独立)", "(independent)"))
                            )
                        }
                    }
                };
                self.kv(lang.pick("Agent 主题", "Agent Theme"), &agent_theme_line);
                let surface_line = match agent_theme {
                    Some(resolved) if state.agent.surface_mode == AgentSurfaceMode::Auto => {
                        format!(
                            "auto → {}",
                            effective_surface_label_for(resolved.effective_agent_surface, lang)
                        )
                    }
                    _ => surface_mode_label_for(state.agent.surface_mode, lang).to_string(),
                };
                self.kv(lang.pick("Agent 表面", "Agent Surface"), &surface_line);
                let targets_line = match config.agent_targets.as_deref() {
                    Some([]) => lang
                        .pick(
                            "无（仅生成 generated/agents/*）",
                            "none (generated/agents/* only)",
                        )
                        .to_string(),
                    Some(list) => list.join(", "),
                    None => self.dim(lang.pick(
                        "未配置 — 运行 `kiseki agent targets` 选择",
                        "not configured — run `kiseki agent targets`",
                    )),
                };
                self.kv(lang.pick("目标 Agent", "Agent Targets"), &targets_line);
                if config.agent_terminal_profile {
                    self.kv(
                        lang.pick("Agent 终端配置", "Agent Profile"),
                        lang.pick("已开启 (Kiseki Agent)", "enabled (Kiseki Agent)"),
                    );
                }
            }
            None => {
                self.kv(
                    lang.pick("主题", "Theme"),
                    lang.pick(
                        "尚未初始化 — 运行 `kiseki init` 一键开始",
                        "Not initialized — run `kiseki init` to get started",
                    ),
                );
            }
        }

        self.header(lang.pick("运行环境", "Environment"));
        self.kv(lang.pick("主题依赖", "Dependencies"), &deps.format(lang));
        self.kv(
            lang.pick("系统 / 终端", "OS / Terminal"),
            &format!(
                "{} · {}",
                env.os.as_str(),
                env.current_terminal
                    .as_deref()
                    .unwrap_or(lang.pick("未识别", "unknown"))
            ),
        );
        let mut flags = Vec::new();
        if env.is_ssh {
            flags.push("SSH");
        }
        if env.is_wsl {
            flags.push("WSL");
        }
        if let Some(mux) = env.multiplexer {
            flags.push(mux.as_str());
        }
        if !flags.is_empty() {
            self.kv(lang.pick("会话上下文", "Session"), &flags.join(" · "));
        }
        self.kv(
            lang.pick("系统外观", "System Appearance"),
            appearance_label_for(env.system_appearance, lang),
        );
        self.kv(
            lang.pick("写入模式", "Write Mode"),
            if config.render_only || env.render_only {
                lang.pick(
                    "render-only（仅输出 generated/）",
                    "render-only (generated/ artifacts only)",
                )
            } else {
                lang.pick(
                    "托管模式（外部 include + 安全软链）",
                    "managed (external include + symlink-safe)",
                )
            },
        );
        self.kv(
            lang.pick("Prompt 策略", "Prompt Policy"),
            prompt_policy_label_for(config.prompt_policy, lang),
        );
        self.kv(
            lang.pick("Prompt 工具链", "Prompt Toolchains"),
            &config.prompt.summary(lang),
        );
        if config.update_channel.is_beta() {
            self.kv(
                lang.pick("更新渠道", "Update Channel"),
                lang.pick("beta（测试版）", "beta (prerelease)"),
            );
        }

        self.header(lang.pick("终端与适配器", "Terminals & Adapters"));
        if adapters.is_empty() {
            self.bullet(lang.pick("未检测到已安装宿主", "No supported hosts detected"));
        }
        for (id, detection) in adapters {
            let (mark, state_txt) = if detection.installed {
                (self.green("✓"), lang.pick("已就绪", "ready"))
            } else {
                (self.dim("·"), lang.pick("未安装", "missing"))
            };
            let kind_label = if detection.installed && detection.config_path.is_none() {
                lang.pick("独立运行", "standalone")
            } else {
                path_kind_label_for(detection.path_kind.label(), lang)
            };
            println!(
                "  {mark} {:<18} {} {}",
                id,
                pad_display_width(state_txt, 10),
                self.dim(kind_label)
            );
            for note in &detection.notes {
                println!("      {}", self.dim(&localize_adapter_note(note, lang)));
            }
        }

        if let Some(artifacts) = artifacts {
            self.header(lang.pick("已编译产物", "Compiled Artifacts"));
            for path in artifacts.paths() {
                println!("  {} generated/{}", self.dim("·"), path);
            }
        }
        println!();
        let cfg_line = match lang {
            Lang::Zh => format!("配置目录: {}", shorten_home(paths.config_dir())),
            Lang::En => format!("Config dir: {}", shorten_home(paths.config_dir())),
        };
        println!("  {}", self.dim(&cfg_line));
        if let Some(notice) = cached_update {
            let msg = match lang {
                Lang::Zh => format!(
                    "✦ 发现新版本 v{}（当前 v{}）— 运行 `kiseki update` 升级",
                    notice.latest_version, notice.current_version
                ),
                Lang::En => format!(
                    "✦ Update available: v{} (current v{}) — run `kiseki update` to upgrade",
                    notice.latest_version, notice.current_version
                ),
            };
            println!("  {}", self.yellow(&msg));
        }
    }

    // ------------------------------------------------------------- update
    pub fn update_report(&self, report: &crate::self_update::UpdateReport) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        match report.status.as_str() {
            "up-to-date" => {
                let msg = match lang {
                    Lang::Zh => format!(
                        "已是最新版本 v{}（渠道 {}）",
                        report.current_version, report.channel
                    ),
                    Lang::En => format!(
                        "Already up to date at v{} (channel: {})",
                        report.current_version, report.channel
                    ),
                };
                self.success(&msg);
            }
            "update-available" => {
                let verb = if report.dry_run {
                    lang.pick("预览更新（未写入）", "Dry-run update preview (not written)")
                } else {
                    lang.pick("发现可用更新", "Update available")
                };
                println!();
                println!(
                    "{} {}: {} → {} {}",
                    self.yellow("✦"),
                    verb,
                    self.dim(&format!("v{}", report.current_version)),
                    self.accent(&format!("v{}", report.target_version)),
                    self.dim(&format!("({})", report.channel))
                );
                if let Some(archive) = report.archive.as_deref() {
                    if report.dry_run {
                        self.kv(lang.pick("目标归档", "Archive"), archive);
                    }
                }
                if let Some(sha) = report.sha256.as_deref() {
                    let short_sha = if sha.len() > 16 { &sha[..16] } else { sha };
                    self.kv("SHA-256", &format!("{short_sha}…"));
                }
                self.kv(
                    lang.pick("二进制路径", "Binary"),
                    &shorten_home(&report.binary_path),
                );
                self.kv(lang.pick("发布页", "Release"), &report.release_url);
            }
            "updated" => {
                println!();
                let verb = if report.downgrade {
                    lang.pick("已切换版本", "Switched version")
                } else {
                    lang.pick("已更新 Kiseki Terminal", "Updated Kiseki Terminal")
                };
                println!(
                    "{} {}: {} → {} {}",
                    self.green("✓"),
                    verb,
                    self.dim(&format!("v{}", report.current_version)),
                    self.green(&format!("v{}", report.target_version)),
                    self.dim(&format!("({})", report.channel))
                );
                self.kv(
                    lang.pick("安装路径", "Binary"),
                    &shorten_home(&report.binary_path),
                );
                if report.post_sync.deps_ran {
                    let deps_state = if report.post_sync.deps_ok {
                        self.green(lang.pick("已同步", "synced"))
                    } else {
                        self.yellow(lang.pick("部分失败（见下方提示）", "partial (see warnings)"))
                    };
                    self.kv(lang.pick("依赖工具", "Vendored Tools"), &deps_state);
                }
                if report.post_sync.refresh_ran && report.post_sync.refresh_ok {
                    self.kv(
                        lang.pick("主题产物", "Theme Artifacts"),
                        &self.green(lang.pick("已刷新", "refreshed")),
                    );
                }
                self.kv(lang.pick("发布说明", "Release"), &report.release_url);
            }
            "managed" => {
                let msg = match lang {
                    Lang::Zh => format!(
                        "Kiseki v{} → v{}（当前由 {} 托管，跳过原地覆写）",
                        report.current_version, report.target_version, report.install_source
                    ),
                    Lang::En => format!(
                        "Kiseki v{} → v{} (managed by {}; skipping in-place replacement)",
                        report.current_version, report.target_version, report.install_source
                    ),
                };
                self.info(&msg);
            }
            "downgrade-blocked" | "read-only" => {
                // Caller turns `!report.ok` into an error line via `report.hint`,
                // so avoid printing duplicate messages here.
                return;
            }
            _ => {
                self.info(&format!(
                    "v{} → v{} ({})",
                    report.current_version, report.target_version, report.status
                ));
            }
        }

        if let Some(hint) = report.hint.as_deref() {
            self.info(hint);
        }
        for warn in &report.warnings {
            self.warn(warn);
        }
    }

    pub fn update_channel(
        &self,
        channel: UpdateChannel,
        previous: Option<UpdateChannel>,
        source: &crate::self_update::InstallSource,
        binary_path: &std::path::Path,
        auto_update_check: bool,
        dry_run: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let label = match (channel, lang) {
            (UpdateChannel::Stable, Lang::Zh) => "stable（正式版）",
            (UpdateChannel::Stable, Lang::En) => "stable (GA releases)",
            (UpdateChannel::Beta, Lang::Zh) => "beta（测试版 / 预发布）",
            (UpdateChannel::Beta, Lang::En) => "beta (prereleases + stable)",
        };
        if let Some(prev) = previous {
            if dry_run {
                let msg = match lang {
                    Lang::Zh => format!(
                        "预览变更（未写入）：更新渠道 {} → {}",
                        prev.as_str(),
                        channel.as_str()
                    ),
                    Lang::En => format!(
                        "Dry-run preview (not written): update channel {} → {}",
                        prev.as_str(),
                        channel.as_str()
                    ),
                };
                self.info(&msg);
            } else if prev == channel {
                let msg = match lang {
                    Lang::Zh => format!("当前更新渠道已是 {label}"),
                    Lang::En => format!("Update channel is already set to {label}"),
                };
                self.success(&msg);
            } else {
                let msg = match lang {
                    Lang::Zh => format!("更新渠道已切换为 {label}（已保存至 config.toml）"),
                    Lang::En => {
                        format!("Update channel switched to {label} (saved to config.toml)")
                    }
                };
                self.success(&msg);
            }
            if source.is_self_updatable() {
                self.info(lang.pick(
                    "运行 `kiseki update` 立即按新渠道检查并更新（或加 `--apply` 一步完成）。",
                    "Run `kiseki update` to sync with the new channel (or pass `--apply`).",
                ));
            } else if let Some(hint) = source.upgrade_hint(lang) {
                self.warn(&hint);
            }
            return;
        }

        self.header(lang.pick("更新渠道与安装来源", "Update Channel & Install Source"));
        self.kv(
            lang.pick("当前版本", "Current Version"),
            concat!("v", env!("CARGO_PKG_VERSION")),
        );
        self.kv(lang.pick("更新渠道", "Update Channel"), label);
        self.kv(
            lang.pick("自动检查提示", "Auto Check"),
            if auto_update_check {
                lang.pick(
                    "开启（`kiseki update mute` 关闭）",
                    "enabled (`kiseki update mute` to disable)",
                )
            } else {
                lang.pick(
                    "关闭（`kiseki update unmute` 开启）",
                    "disabled (`kiseki update unmute` to enable)",
                )
            },
        );
        self.kv(lang.pick("安装来源", "Install Source"), source.as_str());
        self.kv(
            lang.pick("二进制路径", "Binary Path"),
            &shorten_home(binary_path),
        );
        if let Some(hint) = source.upgrade_hint(lang) {
            println!();
            self.info(&hint);
        }
    }

    // ------------------------------------------------------------- deps
    pub fn deps(&self, probes: &[ToolProbe]) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        self.header(lang.pick("主题能力清单", "Dependencies & Capabilities"));
        println!(
            "  {}",
            self.dim(&format!(
                "{}  {}  {}  {}  {}",
                pad_display_width(lang.pick("工具", "Tool"), 26),
                pad_display_width(lang.pick("状态", "Status"), 10),
                pad_display_width(lang.pick("来源", "Source"), 8),
                pad_display_width(lang.pick("版本", "Version"), 14),
                lang.pick("修复命令", "Remedy"),
            ))
        );
        for probe in probes {
            let (mark, status, remedy) = match (probe.status, probe.compatible) {
                (ToolStatus::Missing, _) => (
                    self.red("✗"),
                    lang.pick("缺失", "missing"),
                    probe.remedy.as_str(),
                ),
                (_, Some(false)) => (
                    self.yellow("!"),
                    lang.pick("不兼容", "incompat"),
                    probe.remedy.as_str(),
                ),
                _ => (self.green("✓"), lang.pick("已就绪", "ready"), "—"),
            };
            println!(
                "  {:<26}  {mark} {}  {}  {:<14}  {remedy}",
                probe.tool_id,
                pad_display_width(status, 8),
                pad_display_width(tool_source_label_for(probe.status, lang), 8),
                probe.version.as_deref().unwrap_or("—")
            );
            if probe.status == ToolStatus::Missing || probe.compatible == Some(false) {
                let cap_note = match lang {
                    Lang::Zh => format!("受影响能力：{}", probe.capability),
                    Lang::En => format!("Affects: {}", probe.capability),
                };
                self.bullet(&self.dim(&cap_note));
            }
        }
    }

    // ------------------------------------------------------------- doctor
    pub fn doctor(&self, report: &DoctorReport) {
        let lang = self.lang;
        self.header(lang.pick("环境诊断 · DOCTOR", "Diagnostics · DOCTOR"));
        for check in &report.checks {
            let (marker, label) = match check.status {
                DoctorCheckStatus::Ok => (self.green("✓"), lang.pick("正常", "ok")),
                DoctorCheckStatus::Info => (self.cyan("·"), lang.pick("信息", "info")),
                DoctorCheckStatus::Warning => (self.yellow("!"), lang.pick("提醒", "warn")),
                DoctorCheckStatus::Error => (self.red("✗"), lang.pick("错误", "error")),
            };
            println!("  {marker} {:<28} {}", check.name, self.dim(label));
            let msg = if check.name.ends_with(".note") {
                localize_adapter_note(&check.message, lang)
            } else {
                check.message.clone()
            };
            println!("      {msg}");
            if let Some(hint) = &check.hint {
                println!(
                    "      {} {}",
                    self.dim(lang.pick("建议:", "Hint:")),
                    self.dim(hint)
                );
            }
        }
        println!();
        match lang {
            Lang::Zh => println!(
                "  汇总: {} 正常 · {} 信息 · {} 提醒 · {} 错误",
                report.count(DoctorCheckStatus::Ok),
                report.count(DoctorCheckStatus::Info),
                report.count(DoctorCheckStatus::Warning),
                report.count(DoctorCheckStatus::Error),
            ),
            Lang::En => println!(
                "  Summary: {} ok · {} info · {} warning · {} error",
                report.count(DoctorCheckStatus::Ok),
                report.count(DoctorCheckStatus::Info),
                report.count(DoctorCheckStatus::Warning),
                report.count(DoctorCheckStatus::Error),
            ),
        }
    }

    // -------------------------------------------------------------- themes
    pub fn theme_list(
        &self,
        entries: &[ThemeEntry],
        active: Option<&str>,
        active_agent: Option<&str>,
    ) {
        let lang = self.lang;
        self.header(lang.pick("已安装主题", "Installed Themes"));
        if entries.is_empty() {
            self.bullet(lang.pick("暂无可用主题", "No themes available"));
            return;
        }
        let id_width = entries
            .iter()
            .map(|e| e.id.as_str().len())
            .max()
            .unwrap_or(20)
            .clamp(20, 32);
        for entry in entries {
            let is_active_term = active == Some(entry.id.as_str());
            let is_active_agent = active_agent == Some(entry.id.as_str());
            let marker = if is_active_term {
                self.green("●")
            } else if is_active_agent {
                self.accent("◆")
            } else {
                self.dim("○")
            };
            let source = match (entry.source, lang) {
                (ThemeSource::Bundled, Lang::Zh) => "内置官方",
                (ThemeSource::Bundled, Lang::En) => "built-in",
                (ThemeSource::Official, Lang::Zh) => "官方",
                (ThemeSource::Official, Lang::En) => "official",
                (ThemeSource::Community, Lang::Zh) => "社区包",
                (ThemeSource::Community, Lang::En) => "community",
                (ThemeSource::UserDirectory, Lang::Zh) => "本地目录",
                (ThemeSource::UserDirectory, Lang::En) => "user dir",
            };
            let cat_badge = match entry.category {
                ThemeCategory::Agent => self.accent("[AGENT]"),
                ThemeCategory::Universal => self.green("[BOTH] "),
                ThemeCategory::Terminal => self.dim("[TERM] "),
            };
            let padded_id = format!("{:<width$}", entry.id.as_str(), width = id_width);
            let id_col = if is_active_term {
                self.brand(&padded_id)
            } else if is_active_agent {
                self.accent(&padded_id)
            } else {
                padded_id
            };
            let slot_note = if is_active_agent && !is_active_term {
                format!(
                    " {}",
                    self.accent(lang.pick("(Agent 当前)", "(active agent)"))
                )
            } else {
                String::new()
            };
            println!(
                "  {marker} {cat_badge} {id_col} {:<10} {}{slot_note}",
                entry.version,
                self.dim(source)
            );
            let tuned = if entry.tuned_for.is_empty() {
                String::new()
            } else {
                format!(
                    "  {}",
                    self.dim(&format!("tuned: {}", entry.tuned_for.join(", ")))
                )
            };
            println!(
                "      {}  {}{tuned}",
                entry.name_for(lang),
                self.dim(entry.tagline_for(lang).unwrap_or(""))
            );
        }
        println!();
        println!(
            "  {}",
            self.dim(lang.pick(
                "提示: 运行 `kiseki pick` 交互切换，`kiseki use <id>` 直接应用，或 `kiseki theme [id] info` 查看详情与档位",
                "Tip: run `kiseki pick` to browse, `kiseki use <id>` to apply, or `kiseki theme [id] info` for details & profiles",
            ))
        );
    }

    /// Compact inline summary of a theme's supported profiles.
    pub fn format_profile_strip(
        &self,
        profiles: &[RenderingProfile],
        default_profile: RenderingProfile,
        active_profile: Option<RenderingProfile>,
    ) -> String {
        profiles
            .iter()
            .map(|&p| {
                let mut label = p.as_str().to_string();
                if p == default_profile {
                    label.push_str(" ★");
                }
                if active_profile == Some(p) {
                    self.green(&label)
                } else if p.is_dynamic() {
                    self.cyan(&label)
                } else {
                    self.dim(&label)
                }
            })
            .collect::<Vec<_>>()
            .join(&self.dim(" · "))
    }

    /// Renders a clean, at-a-glance profile table for a theme.
    pub fn profile_overview(
        &self,
        theme_id: &str,
        theme_name: &str,
        resolved: &ResolvedTheme,
        show_active: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let title = match lang {
            Lang::Zh => format!("渲染档位 — {theme_name} ({theme_id})"),
            Lang::En => format!("Render Profiles — {theme_name} ({theme_id})"),
        };
        self.header(&title);
        self.render_profile_rows(resolved, show_active);
        println!();
        println!(
            "  {}",
            self.dim(lang.pick(
                "提示: 运行 `kiseki profile <档位>` 切换；`kiseki theme info` 查看完整主题详情",
                "Tip: run `kiseki profile <tier>` to switch; `kiseki theme info` for full theme details",
            ))
        );
    }

    fn render_profile_rows(&self, resolved: &ResolvedTheme, show_active: bool) {
        let lang = self.lang;
        for profile in resolved.available_profiles() {
            let is_current = show_active && profile == resolved.profile;
            let is_default = profile == resolved.default_profile;
            let marker = if is_current {
                self.green("●")
            } else {
                self.dim("·")
            };
            let raw_name = if is_default {
                format!("{} ★", profile.as_str())
            } else {
                profile.as_str().to_string()
            };
            let padded_name = pad_display_width(&raw_name, 16);
            let name_col = if is_current {
                self.green(&padded_name)
            } else if profile.is_dynamic() {
                self.cyan(&padded_name)
            } else {
                padded_name
            };
            let kind_raw = if profile.is_dynamic() {
                lang.pick("动态", "shader")
            } else {
                lang.pick("内置", "built-in")
            };
            let kind_col = self.dim(&pad_display_width(kind_raw, lang.pick(6, 10)));
            let desc = profile_description_for(profile, lang);
            let active_tag = if is_current {
                format!("  {}", self.green(lang.pick("[当前]", "[active]")))
            } else {
                String::new()
            };
            println!("  {marker} {name_col} {kind_col} {desc}{active_tag}");
        }
        if let Some((requested, effective)) = resolved.profile_fallback() {
            println!();
            let note = match lang {
                Lang::Zh => format!(
                    "当前偏好档位为 `{}`，本主题未声明该档位，实际生效为 `{}`",
                    requested.as_str(),
                    effective.as_str()
                ),
                Lang::En => format!(
                    "Requested profile `{}` is not declared by this theme; using `{}`",
                    requested.as_str(),
                    effective.as_str()
                ),
            };
            self.warn(&note);
        }
        if resolved.declared_shader_profiles.is_empty() {
            println!();
            self.info(lang.pick(
                "本主题未提供动态 Shader，仅包含内置静态与无障碍档位",
                "This theme ships no live shader; built-in static and accessibility profiles are available",
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn theme_info(
        &self,
        pack: &kiseki_schema::ThemePack,
        source: ThemeSource,
        theme: &ResolvedTheme,
        contrast: &ContrastReport,
        root: &std::path::Path,
        is_active: bool,
    ) {
        let lang = self.lang;
        let manifest = &pack.manifest;
        let swatch = swatch_from_resolved(theme);
        self.header(&format!(
            "{}  {}",
            theme.name_for(lang),
            self.swatch_strip(&swatch)
        ));
        if let Some(sub) = manifest.subtitle_for(lang).filter(|s| !s.is_empty()) {
            println!("  {}", self.dim(sub));
            println!();
        }
        let id_display = if is_active {
            format!(
                "{}  {}",
                self.brand(theme.id.as_str()),
                self.green(lang.pick("● 当前使用", "● active"))
            )
        } else {
            theme.id.as_str().to_string()
        };
        self.kv(lang.pick("主题 ID", "Theme ID"), &id_display);
        let authors = manifest
            .authors
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        self.kv(
            lang.pick("版本与作者", "Version & Author"),
            &format!("v{} · {} · {}", manifest.version, authors, manifest.license),
        );
        let source_label = match (source, lang) {
            (ThemeSource::Bundled, Lang::Zh) => "内置官方 (bundled)",
            (ThemeSource::Bundled, Lang::En) => "built-in official",
            (ThemeSource::Official, Lang::Zh) => "官方主题 (official)",
            (ThemeSource::Official, Lang::En) => "official",
            (ThemeSource::Community, Lang::Zh) => "社区主题 (community)",
            (ThemeSource::Community, Lang::En) => "community",
            (ThemeSource::UserDirectory, Lang::Zh) => "本地目录 (local)",
            (ThemeSource::UserDirectory, Lang::En) => "local directory",
        };
        self.kv(lang.pick("来源", "Source"), source_label);
        let appearance_str = match &manifest.paired_theme {
            Some(paired) => match lang {
                Lang::Zh => format!(
                    "{}（配对主题：{}）",
                    appearance_label_for(theme.appearance, lang),
                    paired
                ),
                Lang::En => format!(
                    "{} (paired: {})",
                    appearance_label_for(theme.appearance, lang),
                    paired
                ),
            },
            None => appearance_label_for(theme.appearance, lang).to_string(),
        };
        self.kv(lang.pick("明暗外观", "Appearance"), &appearance_str);
        self.kv(
            lang.pick("主题分类", "Category"),
            category_label_for(manifest.category, lang),
        );
        if !manifest.tuned_for.is_empty() {
            self.kv(
                lang.pick("专项调优", "Tuned For"),
                &manifest.tuned_for.join(" · "),
            );
        }
        if manifest.category != ThemeCategory::Terminal || pack.tokens.agent.is_some() {
            self.kv(
                lang.pick("Agent 表面", "Agent Surface"),
                effective_surface_label_for(theme.effective_agent_surface, lang),
            );
        }
        if !manifest.tags.is_empty() {
            self.kv(lang.pick("标签", "Tags"), &manifest.tags.join(" · "));
        }
        let layers = manifest
            .layers
            .iter()
            .map(|layer| format!("{layer:?}").to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" · ");
        self.kv(lang.pick("包含层级", "Layers"), &layers);
        self.kv(lang.pick("主题目录", "Directory"), &shorten_home(root));

        // --- Declared rendering profiles ---
        self.header(lang.pick("渲染档位（本主题支持）", "Render Profiles (Supported)"));
        self.render_profile_rows(theme, is_active);

        // --- Visual assets & typography ---
        self.header(lang.pick("视觉与资源", "Visuals & Assets"));
        let shader_decl = pack
            .tokens
            .atmosphere
            .as_ref()
            .and_then(|atm| atm.shader.as_ref());
        let shader_summary = match shader_decl {
            Some(shader) if shader.has_shader() => {
                let mut backends = Vec::new();
                if shader.glsl.is_some() {
                    backends.push("GLSL (Ghostty)");
                }
                if shader.hlsl.is_some() {
                    backends.push("HLSL (Windows Terminal)");
                }
                backends.join(" + ")
            }
            _ => lang.pick("无", "none").to_string(),
        };
        self.kv(lang.pick("动态 Shader", "Live Shader"), &shader_summary);
        if let Some(shader) = shader_decl.filter(|s| !s.params.is_empty()) {
            let params_str = shader
                .params
                .iter()
                .map(|(k, v)| match v {
                    kiseki_schema::ShaderParamValue::Number(n) => format!("{k}={n}"),
                    kiseki_schema::ShaderParamValue::Bool(b) => format!("{k}={b}"),
                    kiseki_schema::ShaderParamValue::Color(c) => format!("{k}={}", c.to_hex()),
                })
                .collect::<Vec<_>>()
                .join(" · ");
            self.kv(lang.pick("Shader 参数", "Shader Params"), &params_str);
        }
        let wallpaper_decl = pack
            .tokens
            .atmosphere
            .as_ref()
            .and_then(|atm| atm.wallpaper.as_ref());
        let wallpaper_summary = match wallpaper_decl {
            Some(wp) => {
                let mut parts = vec![wp.path.clone()];
                if let Some(op) = wp.opacity {
                    parts.push(match lang {
                        Lang::Zh => format!("透明度 {op:.2}"),
                        Lang::En => format!("opacity {op:.2}"),
                    });
                }
                if let Some(align) = wp.alignment {
                    parts.push(align.as_str().to_string());
                }
                if let Some(zone) = &wp.code_safe_zone {
                    parts.push(match lang {
                        Lang::Zh => format!(
                            "代码安全区 {} {:.0}%–{:.0}%",
                            zone.side.as_str(),
                            zone.start_x * 100.0,
                            zone.end_x * 100.0
                        ),
                        Lang::En => format!(
                            "safe zone {} {:.0}%–{:.0}%",
                            zone.side.as_str(),
                            zone.start_x * 100.0,
                            zone.end_x * 100.0
                        ),
                    });
                }
                parts.join(" · ")
            }
            None => lang.pick("无", "none").to_string(),
        };
        self.kv(lang.pick("壁纸资源", "Wallpaper"), &wallpaper_summary);

        let mut font_parts = vec![theme.typography.families.join(", ")];
        if let Some(pt) = theme.typography.size_pt {
            font_parts.push(format!("{pt:.1}pt"));
        }
        if let Some(liga) = theme.typography.ligatures {
            font_parts.push(
                if liga {
                    lang.pick("连字开", "ligatures on")
                } else {
                    lang.pick("连字关", "ligatures off")
                }
                .to_string(),
            );
        }
        self.kv(lang.pick("推荐字体", "Typography"), &font_parts.join(" · "));

        self.header(lang.pick("WCAG 可读性对比度", "WCAG Readability Contrast"));
        for check in &contrast.checks {
            let marker = if check.passes_minimum() {
                self.green("✓")
            } else {
                self.red("✗")
            };
            let min_txt = match lang {
                Lang::Zh => format!("最低 {:.1}:1", check.minimum),
                Lang::En => format!("min {:.1}:1", check.minimum),
            };
            println!(
                "  {marker} {:<28} {:>6.2}:1  {}",
                check.name,
                check.ratio,
                self.dim(&min_txt)
            );
        }
        println!();
        if contrast.is_compliant() {
            self.success(lang.pick(
                "WCAG 必检色彩组合全部达标",
                "All required WCAG contrast pairs passed",
            ));
        } else {
            self.error(lang.pick(
                "存在未达标的对比度组合，发布前请先修复",
                "Some contrast pairs failed WCAG requirements; fix before publishing",
            ));
        }
        println!();
        let tip = if is_active {
            lang.pick(
                "提示: 运行 `kiseki profile <档位>` 切换渲染档位，或 `kiseki bg <透明度>` 调节壁纸浓度",
                "Tip: run `kiseki profile <tier>` to switch profiles, or `kiseki bg <opacity>` to tune wallpaper opacity",
            )
            .to_string()
        } else {
            match lang {
                Lang::Zh => format!("提示: 运行 `kiseki use {}` 应用该主题", theme.id),
                Lang::En => format!("Tip: run `kiseki use {}` to apply this theme", theme.id),
            }
        };
        println!("  {}", self.dim(&tip));
    }

    pub fn validation(&self, path: &std::path::Path, validation: &ThemeValidation) {
        let lang = self.lang;
        self.header(lang.pick(
            "主题包安全与规范校验",
            "Theme Pack Security & Schema Validation",
        ));
        self.kv(lang.pick("路径", "Path"), &path.display().to_string());
        let size_txt = match lang {
            Lang::Zh => format!(
                "{} 个文件 · {:.1} KiB",
                validation.file_count,
                validation.total_bytes as f64 / 1024.0
            ),
            Lang::En => format!(
                "{} files · {:.1} KiB",
                validation.file_count,
                validation.total_bytes as f64 / 1024.0
            ),
        };
        self.kv(lang.pick("包体规模", "Pack Size"), &size_txt);
        if let Some(contrast) = &validation.contrast {
            self.kv(
                lang.pick("WCAG 检查", "WCAG Check"),
                if contrast.is_compliant() {
                    lang.pick("通过", "passed")
                } else {
                    lang.pick("未通过", "failed")
                },
            );
        }
        let mut diagnostics: Vec<&Diagnostic> = validation.diagnostics.iter().collect();
        diagnostics.sort_by_key(|diagnostic| diagnostic.severity);
        if diagnostics.is_empty() {
            self.success(lang.pick("未发现安全或规范问题", "No security or schema issues found"));
        }
        for diagnostic in diagnostics {
            let marker = match diagnostic.severity {
                DiagnosticSeverity::Error => self.red("✗"),
                DiagnosticSeverity::Warning => self.yellow("!"),
                DiagnosticSeverity::Info => self.cyan("·"),
            };
            println!("  {marker} {:<36} {}", diagnostic.code, diagnostic.message);
            if let Some(hint) = &diagnostic.hint {
                println!(
                    "      {} {}",
                    self.dim(lang.pick("建议:", "Hint:")),
                    self.dim(hint)
                );
            }
        }
        if !validation.shader_reports.is_empty() {
            self.header(lang.pick("Shader 静态校验（naga）", "Shader Static Validation (naga)"));
            for summary in validation.shader_summaries() {
                println!("  {} {}", self.green("✓"), summary);
            }
        }
        println!();
        if validation.is_valid() {
            self.success(lang.pick(
                "主题包校验通过，符合 Kiseki v2 零代码执行安全规范",
                "Theme pack passed validation (Kiseki v2 zero-script security policy)",
            ));
        } else {
            self.error(lang.pick(
                "主题包存在阻断性错误，已拒绝通过",
                "Theme pack rejected due to fatal validation errors",
            ));
        }
    }

    // --------------------------------------------------------------- fonts
    pub fn fonts(&self, statuses: &[FontStatus], theme_families: &[String]) {
        let lang = self.lang;
        self.header(lang.pick("字体栈探测状态", "Font Stack Availability"));
        self.kv(
            lang.pick("主题推荐栈", "Theme Font Stack"),
            &theme_families.join(" → "),
        );
        for status in statuses {
            let marker = if status.installed {
                self.green("✓")
            } else {
                self.yellow("!")
            };
            let origin = status
                .catalog_id
                .as_deref()
                .map(|id| match lang {
                    Lang::Zh => format!("目录:{id}"),
                    Lang::En => format!("catalog:{id}"),
                })
                .unwrap_or_else(|| lang.pick("字面族名", "literal family").to_string());
            println!(
                "  {marker} {:<24} {:<26} {}",
                status.requested,
                status.resolved_family,
                self.dim(&origin)
            );
            if let Some(path) = &status.path {
                println!("      {}", self.dim(&path.display().to_string()));
            }
        }
        if statuses.iter().any(|status| !status.installed) {
            println!();
            self.warn(lang.pick(
                "部分推荐字体尚未安装，可运行 `kiseki fonts install` 并行下载安装",
                "Some recommended fonts are missing — run `kiseki fonts install` to download them in parallel",
            ));
            println!(
                "  {}",
                self.dim(lang.pick(
                    "当前将自动回退到本机已安装的等宽与 CJK 字体，不影响正常使用",
                    "Falling back to installed system monospace & CJK fonts in the meantime",
                ))
            );
        }
    }

    // ------------------------------------------------------------ journals
    pub fn journals(&self, summaries: &[kiseki_tx::JournalSummary]) {
        let lang = self.lang;
        self.header(lang.pick("事务快照日志", "Transaction Snapshots"));
        if summaries.is_empty() {
            self.bullet(lang.pick("暂无历史变更记录", "No transaction history recorded yet"));
            return;
        }
        for summary in summaries {
            println!(
                "  {} {:<24} {:<10} {}",
                self.cyan("·"),
                summary.tx_id,
                summary.profile,
                self.dim(&summary.command)
            );
            let detail = match lang {
                Lang::Zh => format!(
                    "主题={} · 文件数={} · 路径={}",
                    summary.theme,
                    summary.entries,
                    summary.path.display()
                ),
                Lang::En => format!(
                    "theme={} · files={} · path={}",
                    summary.theme,
                    summary.entries,
                    summary.path.display()
                ),
            };
            println!("      {}", self.dim(&detail));
        }
        println!();
        println!(
            "  {}",
            self.dim(lang.pick(
                "提示: 运行 `kiseki rollback <tx-id>` 恢复到任意快照",
                "Tip: run `kiseki rollback <tx-id>` to restore any snapshot",
            ))
        );
    }

    pub fn rollback(&self, report: &RollbackReport) {
        let lang = self.lang;
        self.header(lang.pick("事务回滚完成", "Transaction Rollback Complete"));
        self.kv(lang.pick("回滚目标", "Target Tx"), &report.tx_id);
        let restored_count = match lang {
            Lang::Zh => format!("{} 个", report.restored.len()),
            Lang::En => format!("{} file(s)", report.restored.len()),
        };
        self.kv(lang.pick("已恢复文件", "Restored Files"), &restored_count);
        self.kv(
            lang.pick("当前主题", "Active Theme"),
            report.state.active_theme.as_str(),
        );
        for path in &report.restored {
            self.bullet(&path.display().to_string());
        }
        self.success(lang.pick(
            "已精准还原至变更前状态",
            "Restored host configs and state cleanly",
        ));
    }

    // ----------------------------------------------------------- migration
    pub fn migration_plan(&self, plan: &MigrationPlan) {
        let lang = self.lang;
        self.header(lang.pick("v1 → v2 自动迁移计划", "v1 → v2 Migration Plan"));
        for line in plan.summary_for(lang) {
            self.bullet(&line);
        }
        println!();
        self.info(lang.pick(
            "尚未修改任何文件；运行 `kiseki migrate --apply` 执行备份并迁移",
            "No files modified yet; run `kiseki migrate --apply` to back up and migrate",
        ));
    }

    pub fn migration_report(&self, report: &MigrationReport) {
        let lang = self.lang;
        self.header(lang.pick("v1 → v2 迁移完成", "v1 → v2 Migration Complete"));
        self.kv(
            lang.pick("完整备份", "Backup Dir"),
            &report.backup_dir.display().to_string(),
        );
        let hooks_txt = match lang {
            Lang::Zh => format!("{} 处", report.removed_marker_blocks.len()),
            Lang::En => format!("{}", report.removed_marker_blocks.len()),
        };
        let shims_txt = match lang {
            Lang::Zh => format!("{} 个", report.deleted_shims.len()),
            Lang::En => format!("{}", report.deleted_shims.len()),
        };
        self.kv(lang.pick("清理旧钩子", "Removed Hooks"), &hooks_txt);
        self.kv(lang.pick("清理旧 shim", "Removed Shims"), &shims_txt);
        for path in &report.removed_marker_blocks {
            self.bullet(&path.display().to_string());
        }
        for path in &report.deleted_shims {
            let line = match lang {
                Lang::Zh => format!("已移除旧命令 shim: {}", path.display()),
                Lang::En => format!("Removed legacy command shim: {}", path.display()),
            };
            self.bullet(&line);
        }
        for note in &report.notes {
            self.info(note);
        }
        if let Some(state) = &report.state {
            let msg = match lang {
                Lang::Zh => format!(
                    "已导入原有偏好：{} · {}",
                    state.active_theme,
                    profile_label_for(state.rendering.profile, lang)
                ),
                Lang::En => format!(
                    "Imported preferences: {} · {}",
                    state.active_theme,
                    profile_label_for(state.rendering.profile, lang)
                ),
            };
            self.success(&msg);
        }
    }

    // ----------------------------------------------------------- uninstall
    pub fn uninstall(&self, report: &TransactionReport, purged: bool, incomplete: bool) {
        let lang = self.lang;
        self.header(if incomplete {
            lang.pick("卸载未完全完成", "Uninstall Incomplete")
        } else {
            lang.pick("卸载完成", "Uninstall Complete")
        });
        for target in &report.targets {
            let (marker, status_label) = target_badge(self, target.status);
            println!(
                "  {marker} {:<32} {}",
                target.adapter,
                self.dim(status_label)
            );
        }
        if incomplete {
            self.warn(lang.pick(
                "部分宿主配置未能撤销，已保留 generated/、journal/ 与 wt-baseline.json 以便修复权限后重试 `kiseki uninstall`",
                "Some host mounts could not be detached; kept generated/, journal/, and wt-baseline.json so you can fix permissions and retry `kiseki uninstall`",
            ));
        } else {
            self.success(if purged {
                lang.pick(
                    "已干净移除所有宿主挂载、生成产物、本地主题与日志",
                    "Cleanly removed all host mounts, generated files, local themes, and journals",
                )
            } else {
                lang.pick(
                    "已干净撤销所有宿主挂载；个人配置与主题包已保留（加 `--purge` 可彻底清除）",
                    "Cleanly detached all host mounts; config and theme packs kept (pass `--purge` to delete everything)",
                )
            });
        }
    }

    // ---------------------------------------------------------------- init
    #[allow(clippy::too_many_arguments)]
    pub fn init_summary(
        &self,
        config: &Config,
        state: &State,
        theme: Option<&ResolvedTheme>,
        report: Option<&TransactionReport>,
        paths: &KisekiPaths,
        on_path: bool,
        current_exe: Option<&std::path::Path>,
        deps: &[ToolProbe],
        shell_load_blocked: bool,
    ) {
        let lang = self.lang;
        let swatch = theme.map(swatch_from_resolved);
        self.banner(swatch.as_ref());
        let partial = report.is_some_and(TransactionReport::has_blocking_targets);
        self.header(if partial {
            lang.pick("初始化部分完成", "Setup Partially Complete")
        } else {
            lang.pick("初始化完成", "Setup Complete")
        });
        self.kv(
            lang.pick("首发主题", "Starter Theme"),
            &theme
                .map(|t| format!("{} ({})", t.name, state.active_theme))
                .unwrap_or_else(|| state.active_theme.as_str().to_string()),
        );
        self.kv(
            lang.pick("渲染档位", "Render Profile"),
            profile_label_for(state.rendering.profile, lang),
        );
        self.kv(
            lang.pick("Prompt 策略", "Prompt Policy"),
            prompt_policy_label_for(config.prompt_policy, lang),
        );
        self.kv(
            lang.pick("Prompt 工具链", "Prompt Toolchains"),
            &config.prompt.summary(lang),
        );
        if config.update_channel.is_beta() {
            self.kv(
                lang.pick("更新渠道", "Update Channel"),
                lang.pick("beta（测试版）", "beta (prerelease)"),
            );
        }
        self.kv(
            lang.pick("写入模式", "Write Mode"),
            if config.render_only {
                lang.pick(
                    "render-only（不修改宿主配置）",
                    "render-only (no host config edits)",
                )
            } else {
                lang.pick("非侵入托管", "non-invasive managed")
            },
        );
        self.kv(
            lang.pick("短别名", "Short Aliases"),
            if config.shell_aliases {
                lang.pick("已开启 (theme / themes)", "enabled (theme / themes)")
            } else {
                lang.pick("关闭（统一使用 kiseki）", "disabled (use `kiseki`)")
            },
        );
        if let Some(report) = report {
            self.kv(
                lang.pick("同步版本", "Sync Generation"),
                &format!("gen {}", report.state.generation),
            );
            self.print_targets(report, Some(&paths.generated_dir()));
            self.print_reloads(report);
        }
        println!();
        if !on_path {
            self.warn(lang.pick(
                "请新开终端以加载 PATH。如果仍找不到 `kiseki`，请将其安装目录加入 PATH。",
                "Open a new terminal to load PATH. If `kiseki` is still unavailable, add its installation directory to PATH.",
            ));
            if let Some(dir) = current_exe.and_then(|exe| exe.parent()) {
                self.kv(
                    lang.pick("安装目录", "Installation directory"),
                    &dir.display().to_string(),
                );
            }
            println!();
        }
        if partial {
            self.info(lang.pick("常用指令", "Common commands"));
        } else {
            self.success(lang.pick("准备就绪！常用指令：", "Ready! Common commands:"));
        }
        println!(
            "    {}  {}",
            self.accent("kiseki pick"),
            self.dim(lang.pick("交互式切换主题", "Interactive theme picker"))
        );
        println!(
            "    {}  {}",
            self.accent("kiseki doctor"),
            self.dim(lang.pick(
                "检查字体、Shader 与终端冲突",
                "Check fonts, shaders & host configs",
            ))
        );
        println!(
            "    {}  {}",
            self.accent("kiseki rollback"),
            self.dim(lang.pick("一键回滚到上一次快照", "Roll back to the previous snapshot"))
        );
        if on_path && !config.render_only && !partial && !shell_load_blocked {
            println!(
                "  {}",
                self.dim(lang.pick(
                    "请新开终端以加载 Shell 配置。",
                    "Open a new terminal to load the shell configuration.",
                ))
            );
        }
        self.deps(deps);
    }

    pub fn print_reloads(&self, report: &TransactionReport) {
        let lang = self.lang;
        for (adapter, detail) in &report.reload {
            // Suppress verbose steady-state auto-reload notes for passive adapters.
            let passive = detail.contains("on the next prompt")
                || detail.contains("on the next shell prompt")
                || detail.contains("reads the generated jsonc");
            if passive {
                continue;
            }
            let pretty = localize_reload_detail(detail, lang);
            println!("  {} {:<16} {}", self.cyan("↻"), adapter, self.dim(&pretty));
        }
    }

    pub fn partial_apply(&self, report: &TransactionReport) {
        if !self.quiet {
            self.warn(self.lang.pick("部分目标已应用", "Partially applied"));
            self.print_targets(report, None);
        }
    }

    fn print_targets(&self, report: &TransactionReport, generated_dir: Option<&std::path::Path>) {
        let lang = self.lang;
        let mut generated_ok = 0usize;
        let mut generated_failed = Vec::new();
        let mut host_targets = Vec::new();

        for target in &report.targets {
            let is_generated = target.adapter == "generated"
                || generated_dir.is_some_and(|dir| target.target.starts_with(dir))
                || target
                    .target
                    .components()
                    .any(|comp| comp.as_os_str() == "generated");
            if is_generated {
                if matches!(target.status, TargetStatus::Applied | TargetStatus::DryRun) {
                    generated_ok += 1;
                } else {
                    generated_failed.push(target);
                }
            } else {
                host_targets.push(target);
            }
        }

        if generated_ok > 0 {
            let label = generated_dir
                .map(shorten_home)
                .unwrap_or_else(|| "generated/".to_string());
            let items_txt = match lang {
                Lang::Zh => format!("{label} ({generated_ok} 项产物)"),
                Lang::En => format!("{label} ({generated_ok} artifacts)"),
            };
            println!(
                "  {} {:<16} {}  {}",
                self.green("✓"),
                "generated",
                self.dim(&items_txt),
                self.dim(if report.dry_run {
                    lang.pick("预览 (dry-run)", "dry-run")
                } else {
                    lang.pick("已生成", "generated")
                })
            );
        }
        for target in generated_failed.into_iter().chain(host_targets) {
            let (marker, status_label) = target_badge(self, target.status);
            let path = shorten_home(&target.target);
            println!(
                "  {marker} {:<16} {}  {}",
                target.adapter,
                self.dim(&path),
                self.dim(status_label)
            );
            for note in &target.notes {
                if !note.is_empty() && target.status != TargetStatus::Applied {
                    println!("      {}", self.dim(note));
                }
            }
        }
    }

    pub fn recover(&self, state: &State) {
        let lang = self.lang;
        self.header(lang.pick("安全逃生恢复", "Safe Mode Recovery"));
        self.kv(
            lang.pick("当前主题", "Active Theme"),
            state.active_theme.as_str(),
        );
        self.kv(
            lang.pick("渲染档位", "Render Profile"),
            lang.pick(
                "Static（已强制关闭所有 Shader）",
                "Static (all shaders disabled)",
            ),
        );
        self.kv(
            lang.pick("壁纸透明度", "Wallpaper Opacity"),
            lang.pick("恢复默认", "reset to default"),
        );
        self.success(lang.pick(
            "已切回纯静态安全模式，并清理残留预览状态",
            "Switched to static safe mode and cleared any stale preview state",
        ));
    }

    // --------------------------------------------------------------- misc
    pub fn render_profile(&self, profile: RenderingProfile) {
        let msg = match self.lang {
            Lang::Zh => format!("渲染档位已切换为 {}", profile_label_for(profile, self.lang)),
            Lang::En => format!(
                "Render profile switched to {}",
                profile_label_for(profile, self.lang)
            ),
        };
        self.success(&msg);
    }

    pub fn prompt_status(
        &self,
        policy: PromptPolicy,
        preset_name: &str,
        toolchains: &PromptToolchainConfig,
        omp_path: &std::path::Path,
        starship_path: &std::path::Path,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        self.header(lang.pick("Prompt 配置", "Prompt Configuration"));
        self.kv(
            lang.pick("Prompt 策略", "Prompt Policy"),
            prompt_policy_label_for(policy, lang),
        );
        self.kv(lang.pick("视觉预设", "Visual Preset"), preset_name);
        self.kv(
            lang.pick("工具链摘要", "Toolchains"),
            &toolchains.summary(lang),
        );
        let enabled = toolchains.resolve();
        for tier in [
            ToolchainTier::Tier1,
            ToolchainTier::Tier2,
            ToolchainTier::Tier3,
        ] {
            let names: Vec<String> = enabled
                .iter()
                .filter(|tc| tc.tier() == tier)
                .map(|tc| tc.as_str().to_string())
                .collect();
            let value = if names.is_empty() {
                lang.pick("（无）", "(none)").to_string()
            } else {
                names.join(", ")
            };
            self.kv(tier.short_badge(), &value);
        }
        self.header(lang.pick("生成产物", "Generated Artifacts"));
        self.kv("Oh My Posh", &shorten_home(omp_path));
        self.kv("Starship", &shorten_home(starship_path));
        println!();
        self.info(lang.pick(
            "运行 `kiseki prompt toolchains` 打开交互式多选框，或 `kiseki prompt list` 查看全部 32 个工具链",
            "Run `kiseki prompt toolchains` for interactive selection, or `kiseki prompt list` to inspect all 32 toolchains",
        ));
    }

    pub fn prompt_list(
        &self,
        toolchains: &PromptToolchainConfig,
        installed: &std::collections::BTreeSet<PromptToolchain>,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        for tier in [
            ToolchainTier::Tier1,
            ToolchainTier::Tier2,
            ToolchainTier::Tier3,
        ] {
            self.header(tier.label(lang));
            for &tc in PromptToolchain::ALL.iter().filter(|tc| tc.tier() == tier) {
                let on = toolchains.is_enabled(tc);
                let mark = if on {
                    self.green("✓")
                } else {
                    self.dim("·")
                };
                let state = if on {
                    lang.pick("开启", "on")
                } else {
                    lang.pick("关闭", "off")
                };
                let detected = if installed.contains(&tc) {
                    self.green(lang.pick("已探测", "found"))
                } else {
                    self.dim(lang.pick("未安装", "absent"))
                };
                let engine = if tc.supports_starship() {
                    "OMP+Starship"
                } else {
                    "OMP"
                };
                println!(
                    "  {mark} {:<11} {}  {}  {}  {}",
                    tc.as_str(),
                    pad_display_width(state, 5),
                    detected,
                    self.dim(&format!("{engine:<12}")),
                    self.dim(tc.description(lang)),
                );
            }
        }
        println!();
        self.info(lang.pick(
            "分组快捷名：@tier1 @tier2 @tier3 @js @py @cloud @infra @build @pkg @all @default",
            "Group shorthands: @tier1 @tier2 @tier3 @js @py @cloud @infra @build @pkg @all @default",
        ));
    }

    pub fn compose(&self, state: &State) {
        let lang = self.lang;
        let follow_base = lang.pick("跟随基础主题", "follow base theme");
        self.header(lang.pick("按层混搭配置", "Layer Composition"));
        self.kv(
            lang.pick("基础主题", "Base Theme"),
            state.active_theme.as_str(),
        );
        self.kv(
            lang.pick("L1 配色", "L1 Palette"),
            state
                .composition
                .palette
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or(follow_base),
        );
        self.kv(
            lang.pick("L2 语法", "L2 Syntax"),
            state
                .composition
                .syntax
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or(lang.pick("自动推导", "auto-derived")),
        );
        self.kv(
            lang.pick("L3 氛围/Shader", "L3 Atmosphere"),
            state
                .composition
                .atmosphere
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or(follow_base),
        );
        self.kv(
            lang.pick("L4 字体", "L4 Typography"),
            state
                .composition
                .typography
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or(follow_base),
        );
        self.kv(
            lang.pick("L5 覆盖项", "L5 Overrides"),
            state
                .composition
                .overrides
                .as_ref()
                .map(|id| id.as_str())
                .unwrap_or(follow_base),
        );
        self.success(lang.pick(
            "混搭组合已保存并应用",
            "Layer composition saved and applied",
        ));
    }

    pub fn print_plain(&self, text: &str) {
        if !self.quiet {
            println!("{text}");
        }
    }

    // ------------------------------------------------------------- gallery
    pub fn gallery_list(
        &self,
        themes: &[&GalleryTheme],
        sort: GallerySort,
        installed: &BTreeSet<String>,
        from_cache: bool,
        stale: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let cache_note = if stale {
            lang.pick(" · 离线缓存", " · offline cache")
        } else if from_cache {
            lang.pick(" · 已缓存", " · cached")
        } else {
            ""
        };
        let hdr = match lang {
            Lang::Zh => format!(
                "Kiseki Gallery 社区市场 · {} 套 · 排序: {}{}",
                themes.len(),
                sort.as_str(),
                cache_note
            ),
            Lang::En => format!(
                "Kiseki Gallery · {} theme(s) · sort: {}{}",
                themes.len(),
                sort.as_str(),
                cache_note
            ),
        };
        self.header(&hdr);
        if themes.is_empty() {
            self.info(lang.pick("未找到匹配的社区主题", "No matching community themes found"));
            return;
        }
        for theme in themes {
            let swatch = swatch_from_gallery_palette(&theme.preview.palette);
            let strip = if self.color {
                format!(
                    "{}{}{} ",
                    self.paint_rgb(swatch.accent, "█", false),
                    self.paint_rgb(swatch.secondary, "█", false),
                    self.paint_rgb(swatch.star, "█", false),
                )
            } else {
                String::new()
            };
            let canonical_id = theme.canonical_id();
            let status_mark = if installed.contains(&canonical_id)
                || (theme.owner_slug().is_none() && installed.contains(&theme.id))
            {
                self.green("✓")
            } else {
                self.dim("+")
            };
            let mut caps = Vec::new();
            if theme.capabilities.has_wallpaper {
                caps.push(lang.pick("壁纸", "Wallpaper"));
            }
            if theme.capabilities.has_shader {
                caps.push("Shader");
            }
            if !theme.capabilities.wcag_grade.is_empty() {
                caps.push(theme.capabilities.wcag_grade.as_str());
            }
            let cap_str = if caps.is_empty() {
                String::new()
            } else {
                format!(" [{}]", caps.join("/"))
            };
            let cat_badge = match theme.category {
                ThemeCategory::Agent => format!("{} ", self.accent("[AGENT]")),
                ThemeCategory::Universal => format!("{} ", self.green("[BOTH]")),
                ThemeCategory::Terminal => String::new(),
            };
            println!(
                "  {status_mark} {strip}{cat_badge}{} {} ★{:<5} ↓{:<6} {}",
                pad_display_width(&self.accent(&canonical_id), 26),
                pad_display_width(theme.name_for(lang), 20),
                theme.metrics.stars,
                theme.metrics.downloads,
                self.dim(&format!("v{}{cap_str}", theme.version))
            );
            let sub = theme.subtitle_for(lang);
            if !sub.is_empty() {
                println!("      {}", self.dim(sub));
            }
        }
        println!();
        self.info(lang.pick(
            "安装主题：kiseki theme install @owner/id && kiseki use <id>（无同名冲突时可省略 @owner/）",
            "Install: kiseki theme install @owner/id && kiseki use <id> (short ID works when unambiguous)",
        ));
    }

    pub fn gallery_info(
        &self,
        theme: &GalleryTheme,
        updates: Option<&GalleryThemeUpdateNotes>,
        installed: bool,
    ) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let canonical_id = theme.canonical_id();
        self.header(&format!("{} ({})", theme.name_for(lang), canonical_id));
        self.kv(lang.pick("版本", "Version"), &format!("v{}", theme.version));
        self.kv(
            lang.pick("明暗属性", "Appearance"),
            appearance_label_for(theme.appearance, lang),
        );
        self.kv(
            lang.pick("主题分类", "Category"),
            category_label_for(theme.category, lang),
        );
        if !theme.tuned_for.is_empty() {
            self.kv(
                lang.pick("专项调优", "Tuned For"),
                &theme.tuned_for.join(", "),
            );
        }
        let sub = theme.subtitle_for(lang);
        if !sub.is_empty() {
            self.kv(lang.pick("简介", "Description"), sub);
        }
        if !theme.authors.is_empty() {
            let names: Vec<&str> = theme.authors.iter().map(|a| a.name.as_str()).collect();
            self.kv(lang.pick("作者", "Authors"), &names.join(", "));
        }
        self.kv(
            lang.pick("仓库", "Repository"),
            &format!("https://github.com/{}", theme.repo),
        );
        self.kv(lang.pick("许可证", "License"), &theme.license);
        self.kv(
            lang.pick("热度指标", "Metrics"),
            &format!(
                "★ {} (+{} / 7d) · ↓ {} (+{} / 30d)",
                theme.metrics.stars,
                theme.metrics.stars7d,
                theme.metrics.downloads,
                theme.metrics.downloads30d
            ),
        );
        let cap_line = match lang {
            Lang::Zh => format!(
                "壁纸: {} · Shader: {} · WCAG: {}",
                if theme.capabilities.has_wallpaper {
                    "是"
                } else {
                    "否"
                },
                if theme.capabilities.has_shader {
                    theme.capabilities.shader_profiles.join("/")
                } else {
                    "无".to_string()
                },
                if theme.capabilities.wcag_grade.is_empty() {
                    "-"
                } else {
                    &theme.capabilities.wcag_grade
                }
            ),
            Lang::En => format!(
                "Wallpaper: {} · Shader: {} · WCAG: {}",
                if theme.capabilities.has_wallpaper {
                    "yes"
                } else {
                    "no"
                },
                if theme.capabilities.has_shader {
                    theme.capabilities.shader_profiles.join("/")
                } else {
                    "none".to_string()
                },
                if theme.capabilities.wcag_grade.is_empty() {
                    "-"
                } else {
                    &theme.capabilities.wcag_grade
                }
            ),
        };
        self.kv(lang.pick("能力披露", "Capabilities"), &cap_line);
        self.kv(
            lang.pick("本机状态", "Local Status"),
            if installed {
                lang.pick("已安装", "installed")
            } else {
                lang.pick("未安装", "not installed")
            },
        );
        if let Some(notes) = updates {
            if let Some(text) = notes.release_notes.as_deref().filter(|s| !s.is_empty()) {
                self.header(lang.pick("最近更新说明", "Latest Release Notes"));
                for line in text.lines().take(8) {
                    self.bullet(line);
                }
            }
        }
        println!();
        let install_hint = match lang {
            Lang::Zh => format!(
                "安装命令：kiseki theme install {} && kiseki use {}",
                canonical_id, canonical_id
            ),
            Lang::En => format!(
                "Install: kiseki theme install {} && kiseki use {}",
                canonical_id, canonical_id
            ),
        };
        self.info(&install_hint);
    }

    /// Subtle footer caption printed below an inline terminal screenshot preview.
    pub fn preview_caption(&self, protocol: &str) {
        if self.quiet {
            return;
        }
        let text = match self.lang {
            Lang::Zh => format!("实机截图预览 ({protocol}) · 传 `--no-preview` 可隐藏"),
            Lang::En => format!("Screenshot preview ({protocol}) · pass `--no-preview` to hide"),
        };
        println!("  {} {}", self.accent("✦"), self.dim(&text));
    }

    pub fn theme_updates(&self, outcomes: &[UpdateOutcome], dry_run: bool) {
        if self.quiet {
            return;
        }
        let lang = self.lang;
        let title = if dry_run {
            lang.pick(
                "社区主题更新检查（dry-run）",
                "Community Theme Updates (dry-run)",
            )
        } else {
            lang.pick("社区主题更新结果", "Community Theme Updates")
        };
        self.header(title);
        if outcomes.is_empty() {
            self.info(lang.pick(
                "尚无通过 Kiseki Gallery 安装的社区主题",
                "No community themes installed from Kiseki Gallery yet",
            ));
            return;
        }
        for outcome in outcomes {
            let from = outcome.from_version.as_deref().unwrap_or("-");
            let to = outcome.to_version.as_deref().unwrap_or("-");
            let badge = match outcome.status.as_str() {
                "updated" => self.green(lang.pick("✓ 已更新", "✓ updated")),
                "available" => self.cyan(lang.pick("↑ 可更新", "↑ available")),
                "up-to-date" => self.dim(lang.pick("· 已最新", "· up to date")),
                _ => self.yellow(lang.pick("~ 已跳过", "~ skipped")),
            };
            let note = outcome
                .note
                .as_deref()
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            println!(
                "  {badge}  {:<20} {from} → {to}{}",
                outcome.id,
                self.dim(&note)
            );
        }
    }
}

pub fn swatch_from_gallery_palette(palette: &GalleryPalettePreview) -> ThemeSwatch {
    let mut swatch = ThemeSwatch::default();
    if let Some(rgb) = parse_hex_rgb(&palette.base) {
        swatch.bg = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.surface0) {
        swatch.surface = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.text_primary) {
        swatch.fg = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.accent_primary) {
        swatch.accent = rgb;
        swatch.border = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.accent_secondary) {
        swatch.secondary = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.keyword) {
        swatch.tertiary = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.string) {
        swatch.dot_green = rgb;
    }
    if let Some(rgb) = parse_hex_rgb(&palette.function) {
        swatch.star = rgb;
    }
    swatch
}

fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Converts a resolved Kiseki theme into a compact TUI/CLI [`ThemeSwatch`].
pub fn swatch_from_resolved(theme: &ResolvedTheme) -> ThemeSwatch {
    let p = &theme.palette;
    ThemeSwatch::from_theme_colors(
        p.surfaces.base,
        p.surfaces.surface0,
        theme.ui.border,
        p.text.primary,
        p.text.muted,
        p.accents.primary,
        p.accents.secondary,
        p.accents.tertiary,
        p.ansi.bright_yellow,
        p.ansi.red,
        p.ansi.yellow,
        p.ansi.green,
    )
}

fn target_badge(ui: &Ui, status: TargetStatus) -> (String, &'static str) {
    let lang = ui.lang();
    match status {
        TargetStatus::Applied => (ui.green("✓"), lang.pick("已应用", "applied")),
        TargetStatus::RenderOnly => (
            ui.yellow("~"),
            lang.pick("仅渲染产物 (render-only)", "render-only"),
        ),
        TargetStatus::Skipped => (ui.dim("·"), lang.pick("跳过", "skipped")),
        TargetStatus::DryRun => (ui.cyan("?"), lang.pick("预览 (dry-run)", "dry-run")),
        TargetStatus::RolledBack => (ui.red("✗"), lang.pick("已自动回滚", "rolled back")),
        TargetStatus::Failed => (ui.red("✗"), lang.pick("失败", "failed")),
    }
}

fn path_kind_label_for(label: &'static str, lang: Lang) -> &'static str {
    match (label, lang) {
        ("missing", Lang::Zh) => "未创建",
        ("regular", Lang::Zh) => "常规文件",
        ("writable-symlink", Lang::Zh) => "可写软链",
        ("readonly-symlink", Lang::Zh) => "只读软链",
        ("readonly-file", Lang::Zh) => "只读文件",
        _ => label,
    }
}

fn tool_source_label_for(status: ToolStatus, lang: Lang) -> &'static str {
    match (status, lang) {
        (ToolStatus::System, Lang::Zh) => "系统",
        (ToolStatus::Vendored, Lang::Zh) => "内置",
        (ToolStatus::Missing, Lang::Zh) => "缺失",
        _ => status.as_str(),
    }
}

/// Human label for a rendering profile (Chinese default).
pub fn profile_label(profile: RenderingProfile) -> &'static str {
    profile_label_for(profile, Lang::Zh)
}

/// Concise plain-language description of each rendering profile.
pub fn profile_description_for(profile: RenderingProfile, lang: Lang) -> &'static str {
    match (profile, lang) {
        (RenderingProfile::Static, Lang::Zh) => "静态壁纸 + 配色，零 Shader 开销",
        (RenderingProfile::Static, Lang::En) => "Static wallpaper & palette, zero shader overhead",
        (RenderingProfile::Eco, Lang::Zh) => "低开销氛围光效，适合电池续航与多分屏",
        (RenderingProfile::Eco, Lang::En) => "Low-power ambient FX for battery & split panes",
        (RenderingProfile::Balanced, Lang::Zh) => "完整核心动画，兼顾观感与可读性",
        (RenderingProfile::Balanced, Lang::En) => "Full core animations with text-safe masking",
        (RenderingProfile::Ultra, Lang::Zh) => "全特效高密粒子与光晕，适合独显/演示",
        (RenderingProfile::Ultra, Lang::En) => "Maximum particle density & bloom for high-end GPUs",
        (RenderingProfile::Accessibility, Lang::Zh) => "禁用壁纸与动画，WCAG AAA 高对比度",
        (RenderingProfile::Accessibility, Lang::En) => {
            "No wallpaper/motion; WCAG AAA high contrast"
        }
    }
}

/// Localized label for a rendering profile.
pub fn profile_label_for(profile: RenderingProfile, lang: Lang) -> &'static str {
    match (profile, lang) {
        (RenderingProfile::Static, Lang::Zh) => "Static (静态)",
        (RenderingProfile::Static, Lang::En) => "Static",
        (RenderingProfile::Eco, Lang::Zh) => "Eco (低功耗)",
        (RenderingProfile::Eco, Lang::En) => "Eco (low power)",
        (RenderingProfile::Balanced, Lang::Zh) => "Balanced (推荐)",
        (RenderingProfile::Balanced, Lang::En) => "Balanced (recommended)",
        (RenderingProfile::Ultra, Lang::Zh) => "Ultra (全特效)",
        (RenderingProfile::Ultra, Lang::En) => "Ultra (full FX)",
        (RenderingProfile::Accessibility, Lang::Zh) => "Accessibility (高对比)",
        (RenderingProfile::Accessibility, Lang::En) => "Accessibility (high contrast)",
    }
}

/// Human label for light/dark appearance (Chinese default).
pub fn appearance_label(appearance: kiseki_types::Appearance) -> &'static str {
    appearance_label_for(appearance, Lang::Zh)
}

/// Localized label for light/dark appearance.
pub fn appearance_label_for(appearance: kiseki_types::Appearance, lang: Lang) -> &'static str {
    match (appearance, lang) {
        (kiseki_types::Appearance::Dark, Lang::Zh) => "暗色 (dark)",
        (kiseki_types::Appearance::Dark, Lang::En) => "dark",
        (kiseki_types::Appearance::Light, Lang::Zh) => "浅色 (light)",
        (kiseki_types::Appearance::Light, Lang::En) => "light",
    }
}

/// Human label for a prompt policy (Chinese default).
pub fn prompt_policy_label(policy: PromptPolicy) -> &'static str {
    prompt_policy_label_for(policy, Lang::Zh)
}

/// Localized label for a prompt policy.
pub fn prompt_policy_label_for(policy: PromptPolicy, lang: Lang) -> &'static str {
    match (policy, lang) {
        (PromptPolicy::ManagedTemplate, Lang::Zh) => "主题完整模板",
        (PromptPolicy::ManagedTemplate, Lang::En) => "Managed theme template",
        (PromptPolicy::PaletteOnly, Lang::Zh) => "仅注入配色（保留原布局）",
        (PromptPolicy::PaletteOnly, Lang::En) => "Palette only (keep layout)",
        (PromptPolicy::Disabled, Lang::Zh) => "关闭",
        (PromptPolicy::Disabled, Lang::En) => "Disabled",
    }
}

/// Localized label for a theme category.
pub fn category_label_for(category: ThemeCategory, lang: Lang) -> &'static str {
    match (category, lang) {
        (ThemeCategory::Terminal, Lang::Zh) => "普通终端 (terminal)",
        (ThemeCategory::Terminal, Lang::En) => "terminal",
        (ThemeCategory::Agent, Lang::Zh) => "Coding Agent (agent)",
        (ThemeCategory::Agent, Lang::En) => "agent (Coding Agent TUI)",
        (ThemeCategory::Universal, Lang::Zh) => "通用：终端 + Agent (universal)",
        (ThemeCategory::Universal, Lang::En) => "universal (terminal + agent)",
    }
}

/// Localized label for a Coding Agent surface transparency mode.
pub fn surface_mode_label_for(mode: AgentSurfaceMode, lang: Lang) -> &'static str {
    match (mode, lang) {
        (AgentSurfaceMode::Auto, Lang::Zh) => "auto（按主题默认）",
        (AgentSurfaceMode::Auto, Lang::En) => "auto (theme default)",
        (AgentSurfaceMode::Transparent, Lang::Zh) => "transparent（透出终端壁纸与 Shader）",
        (AgentSurfaceMode::Transparent, Lang::En) => {
            "transparent (show terminal wallpaper & shader)"
        }
        (AgentSurfaceMode::Solid, Lang::Zh) => "solid（实心护眼底色）",
        (AgentSurfaceMode::Solid, Lang::En) => "solid (opaque readability canvas)",
    }
}

/// Localized label for an effective (resolved) Coding Agent surface mode.
pub fn effective_surface_label_for(mode: AgentTokenSurfaceMode, lang: Lang) -> &'static str {
    match (mode, lang) {
        (AgentTokenSurfaceMode::Transparent, Lang::Zh) => "transparent（透出终端壁纸与 Shader）",
        (AgentTokenSurfaceMode::Transparent, Lang::En) => {
            "transparent (show terminal wallpaper & shader)"
        }
        (AgentTokenSurfaceMode::Solid, Lang::Zh) => "solid（实心护眼底色）",
        (AgentTokenSurfaceMode::Solid, Lang::En) => "solid (opaque readability canvas)",
    }
}

/// Human label for a diagnostic severity.
pub fn severity_label(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Error => "error",
        DiagnosticSeverity::Warning => "warning",
        DiagnosticSeverity::Info => "info",
    }
}

fn localize_reload_detail(detail: &str, lang: Lang) -> String {
    if lang == Lang::En {
        return match detail {
            "sent SIGUSR2 to ghostty" => "sent SIGUSR2 for live reload".to_string(),
            "no running ghostty process found" => {
                "no running Ghostty process (takes effect on next launch)".to_string()
            }
            other => other.to_string(),
        };
    }
    match detail {
        "sent SIGUSR2 to ghostty" => "已发送 SIGUSR2 实时热重载".to_string(),
        "no running ghostty process found" => {
            "未检测到运行中的 Ghostty 进程（下次启动生效）".to_string()
        }
        "sent SIGUSR1 to kitty" => "已发送 SIGUSR1 实时热重载".to_string(),
        "no running kitty process found" => {
            "未检测到运行中的 Kitty 进程（下次启动生效）".to_string()
        }
        "Kitty is not installed" => "未安装 Kitty".to_string(),
        "Ghostty is not installed" => "未安装 Ghostty".to_string(),
        "pkill is unavailable, so no reload signal was sent" => {
            "缺少 pkill，未发送热重载信号（重启终端生效）".to_string()
        }
        "reload skipped for this session" => "当前会话已跳过热重载".to_string(),
        "reload skipped for this session (SSH or unsupported host)" => {
            "当前会话已跳过热重载（SSH 或不支持的宿主）".to_string()
        }
        "Windows Terminal watches settings.json and reloads automatically" => {
            "Windows Terminal 监听 settings.json 并自动热重载".to_string()
        }
        "WezTerm watches wezterm.lua / loaded files and reloads automatically" => {
            "WezTerm 自动监听配置并实时热重载".to_string()
        }
        "WezTerm reload skipped" => "已跳过 WezTerm 热重载".to_string(),
        "Alacritty live_config_reload applies imported theme automatically" => {
            "Alacritty 已自动热重载新主题".to_string()
        }
        "Alacritty reload skipped" => "已跳过 Alacritty 热重载".to_string(),
        "iTerm2 reload skipped" => "已跳过 iTerm2 热重载".to_string(),
        "Terminal reads the profile when it reloads its preferences" => {
            "Apple Terminal 重新载入偏好或新开窗口时生效".to_string()
        }
        "run `:colorscheme kiseki` in Neovim to pick up the updated palette" => {
            "在 Neovim 中运行 `:colorscheme kiseki` 生效".to_string()
        }
        "run `:colorscheme kiseki` in Vim" => "在 Vim 中运行 `:colorscheme kiseki` 生效".to_string(),
        "Helix theme updated; run `:config-reload` inside Helix" => {
            "Helix 主题已更新，在 Helix 内运行 `:config-reload` 生效".to_string()
        }
        "sent SIGUSR1 to hx" => "已发送 SIGUSR1 重载 Helix".to_string(),
        "no running Helix (hx) instance found" => "未检测到运行中的 Helix 实例".to_string(),
        "reloaded tmux via `tmux source-file`" => "已通过 `tmux source-file` 重载 tmux".to_string(),
        "no active tmux server found" => "未检测到运行中的 tmux 服务".to_string(),
        "tmux reload skipped" => "已跳过 tmux 热重载".to_string(),
        "Zellij theme file updated" => "Zellij 主题文件已更新".to_string(),
        "OpenCode theme JSON updated; pick `kiseki` in OpenCode settings if not active" => {
            "OpenCode 主题已更新（若未生效请在设置中选择 `kiseki`）".to_string()
        }
        "Claude Code hot-reloads ~/.claude/themes/kiseki.json; run `/theme` to select `Kiseki` if not active" => {
            "Claude Code 自动热重载 `~/.claude/themes/kiseki.json`（若未生效请运行 `/theme` 选择 `Kiseki`）".to_string()
        }
        "Codex CLI .tmTheme updated; run `/theme` and select `kiseki` if not active" => {
            "Codex CLI 主题已更新（若未生效请运行 `/theme` 选择 `kiseki`）".to_string()
        }
        "Pi Coding Agent hot-reloads ~/.pi/agent/themes/kiseki.json" => {
            "Pi Coding Agent 自动热重载 `~/.pi/agent/themes/kiseki.json`".to_string()
        }
        "Gemini CLI settings.json updated (`ui.customThemes.Kiseki`); restart Gemini CLI or run `/theme`" => {
            "Gemini CLI 配置已更新（`ui.customThemes.Kiseki`），请重启或运行 `/theme`".to_string()
        }
        "Charm Crush theme file updated (~/.config/crush/themes/kiseki.json)" => {
            "Charm Crush 主题已更新（~/.config/crush/themes/kiseki.json）".to_string()
        }
        "agy watches active themes; run '/theme kiseki' to switch and restart for fenced Markdown code blocks" => {
            "agy 自动重载当前主题，可用 /theme kiseki 切换。Markdown 围栏代码块高亮需重启后生效".to_string()
        }
        "bat binary not found; run `bat cache --build` after installing bat" => {
            "未找到 bat，安装后请运行 `bat cache --build`".to_string()
        }
        "git-delta reads generated/delta.gitconfig on next git diff" => {
            "git-delta 将在下次 `git diff` 时自动读取新配色".to_string()
        }
        "lazygit reads generated/lazygit.yml on next launch" => {
            "lazygit 将在下次启动时自动读取新配色".to_string()
        }
        "btop theme updated" => "btop 主题已更新".to_string(),
        other if other.starts_with("iTerm2 Dynamic Profile ") => {
            "iTerm2 动态配置 `Kiseki Active` 已更新并自动热重载".to_string()
        }
        other if other.starts_with("rebuilt bat theme cache") => {
            "已重建 bat 主题缓存（`bat cache --build`）".to_string()
        }
        other => other.to_string(),
    }
}

fn localize_adapter_note(note: &str, lang: Lang) -> String {
    if lang == Lang::En {
        return note.to_string();
    }
    match note {
        "SSH session: host config writes are suppressed" => {
            "SSH 会话：已自动跳过宿主配置写入".to_string()
        }
        "Zsh adapter targets Unix/WSL" => "Zsh 适配器仅适用于 Unix / WSL".to_string(),
        "Bash adapter targets Unix/WSL" => "Bash 适配器仅适用于 Unix / WSL".to_string(),
        "Fish adapter targets Unix/WSL" => "Fish 适配器仅适用于 Unix / WSL".to_string(),
        "Apple Terminal adapter targets macOS" => "Apple Terminal 适配器仅适用于 macOS".to_string(),
        "iTerm2 adapter targets macOS" => "iTerm2 适配器仅适用于 macOS".to_string(),
        "Windows Terminal adapter targets Windows" => {
            "Windows Terminal 适配器仅适用于 Windows".to_string()
        }
        "no .zshrc found; generated env.zsh is available for manual sourcing" => {
            "未找到 .zshrc，已生成 env.zsh 可手动 source（或运行 `kiseki init` 创建）".to_string()
        }
        "no .bashrc found; generated env.bash is available for manual sourcing" => {
            "未找到 .bashrc，已生成 env.bash 可手动 source".to_string()
        }
        "cannot identify the Windows Terminal channel; set KISEKI_WT_SETTINGS to the intended settings.json" => {
            "无法确定 Windows Terminal 渠道，请将 KISEKI_WT_SETTINGS 设为目标 settings.json 路径".to_string()
        }
        other if other.starts_with("no Ghostty config file found") => {
            "未找到 Ghostty 配置文件（运行 `kiseki init` 将自动创建并挂载）".to_string()
        }
        other if other.starts_with("opt-in Tier 2") => {
            "可选 Tier 2 适配器（可通过 `--only` 或 `enabledAdapters` 启用）".to_string()
        }
        other => other.to_string(),
    }
}

/// Computes the visible terminal cell width of `text`, ignoring ANSI CSI escape
/// sequences (e.g. `\x1b[1;32m`).
pub(crate) fn visible_display_width(text: &str) -> usize {
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
            continue;
        }
        width += char_display_width(ch);
    }
    width
}

fn pad_display_width(text: &str, target: usize) -> String {
    let width = visible_display_width(text);
    if width >= target {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(target - width))
    }
}

pub(crate) fn shorten_home(path: &std::path::Path) -> String {
    let raw_full = path.display().to_string();
    let raw = if let Some(unc) = raw_full.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(stripped) = raw_full.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        raw_full
    };
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
    } else {
        std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"))
    };
    if let Ok(home) = home {
        let home = home.strip_prefix(r"\\?\").unwrap_or(&home);
        if !home.is_empty() {
            if cfg!(windows) {
                let raw_norm = raw.replace('/', "\\");
                let home_norm = home.replace('/', "\\");
                if raw_norm.len() >= home_norm.len()
                    && raw_norm[..home_norm.len()].eq_ignore_ascii_case(&home_norm)
                {
                    return format!("~{}", &raw_norm[home_norm.len()..]);
                }
            } else if let Some(stripped) = raw.strip_prefix(home) {
                return format!("~{stripped}");
            }
        }
    }
    raw
}

pub(crate) fn char_display_width(ch: char) -> usize {
    let code = ch as u32;
    let wide = matches!(
        code,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
    );
    if wide {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_width_and_padding_ignore_ansi_escapes_and_count_cjk() {
        let colored = "\x1b[1;32m已探测\x1b[0m";
        assert_eq!(visible_display_width(colored), 6);
        let padded = pad_display_width(colored, 12);
        assert_eq!(visible_display_width(&padded), 12);
        assert!(padded.ends_with("      "));
    }

    #[test]
    fn localize_reload_and_notes_cover_non_ghostty_adapters() {
        assert_eq!(
            localize_reload_detail("sent SIGUSR1 to kitty", Lang::Zh),
            "已发送 SIGUSR1 实时热重载"
        );
        assert!(localize_reload_detail(
            "Windows Terminal watches settings.json and reloads automatically",
            Lang::Zh
        )
        .contains("Windows Terminal"));
        assert!(
            localize_adapter_note("Zsh adapter targets Unix/WSL", Lang::Zh).contains("仅适用于")
        );
    }
}
