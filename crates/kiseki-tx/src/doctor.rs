//! `kiseki doctor` checks (RFC-0001 §3, RFC-0003 §5.1).
//!
//! Doctor is read-only: it never fixes anything unless the CLI explicitly
//! chooses to, which keeps diagnostics safe to run from a rescue TTY.

use kiseki_adapters::{AdapterRegistry, DetectionReport};
use kiseki_platform::{PathKind, Platform};
use kiseki_state::{Config, PreviewRecovery, State};
use kiseki_types::{EnvContext, Result};

/// Severity of one doctor finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DoctorCheckStatus {
    Ok,
    Info,
    Warning,
    Error,
}

impl DoctorCheckStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    pub const fn is_failure(self) -> bool {
        matches!(self, Self::Error)
    }
}

/// One named finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorCheck {
    pub name: String,
    pub status: DoctorCheckStatus,
    pub message: String,
    pub hint: Option<String>,
}

impl DoctorCheck {
    pub fn new(
        name: impl Into<String>,
        status: DoctorCheckStatus,
        message: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            status,
            message: message.into(),
            hint: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// The complete doctor report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, check: DoctorCheck) {
        self.checks.push(check);
    }

    pub fn has_errors(&self) -> bool {
        self.checks.iter().any(|check| check.status.is_failure())
    }

    pub fn count(&self, status: DoctorCheckStatus) -> usize {
        self.checks
            .iter()
            .filter(|check| check.status == status)
            .count()
    }

    pub fn items(&self, status: DoctorCheckStatus) -> impl Iterator<Item = &DoctorCheck> {
        self.checks
            .iter()
            .filter(move |check| check.status == status)
    }
}

/// Runs every read-only check with English diagnostics (backwards-compatible default).
pub fn doctor(
    platform: &dyn Platform,
    registry: &AdapterRegistry,
    env: &EnvContext,
    state: Option<&State>,
    config: Result<Config>,
) -> Result<DoctorReport> {
    doctor_for_lang(
        platform,
        registry,
        env,
        state,
        config,
        kiseki_types::Lang::En,
    )
}

/// Runs every read-only check with diagnostics localized for `lang`.
pub fn doctor_for_lang(
    platform: &dyn Platform,
    registry: &AdapterRegistry,
    env: &EnvContext,
    state: Option<&State>,
    config: Result<Config>,
    lang: kiseki_types::Lang,
) -> Result<DoctorReport> {
    use kiseki_types::Lang;

    let mut report = DoctorReport::new();
    let paths = platform.paths();

    // --- paths -----------------------------------------------------------
    match platform.inspect(paths.config_dir()) {
        PathKind::Missing => report.push(DoctorCheck::new(
            "paths.config",
            DoctorCheckStatus::Info,
            match lang {
                Lang::Zh => format!(
                    "{} 尚未创建；运行 `kiseki init` 后会自动生成",
                    paths.config_dir().display()
                ),
                Lang::En => format!(
                    "{} does not exist yet; `kiseki init` will create it",
                    paths.config_dir().display()
                ),
            },
        )),
        kind if kind.is_writable() => report.push(DoctorCheck::new(
            "paths.config",
            DoctorCheckStatus::Ok,
            match lang {
                Lang::Zh => format!("{} 可写", paths.config_dir().display()),
                Lang::En => format!("{} is writable", paths.config_dir().display()),
            },
        )),
        kind => report.push(
            DoctorCheck::new(
                "paths.config",
                DoctorCheckStatus::Warning,
                match lang {
                    Lang::Zh => format!("{} 状态为 {}", paths.config_dir().display(), kind.label()),
                    Lang::En => format!("{} is {}", paths.config_dir().display(), kind.label()),
                },
            )
            .with_hint(lang.pick(
                "请将 KISEKI_HOME 移至可写目录或修复目录权限",
                "move KISEKI_HOME to a writable directory or fix permissions",
            )),
        ),
    }

    // --- config ----------------------------------------------------------
    let loaded_config = config.as_ref().ok().cloned();
    match config {
        Ok(config) => {
            if config.render_only {
                report.push(DoctorCheck::new(
                    "config.render-only",
                    DoctorCheckStatus::Info,
                    lang.pick(
                        "config.toml 已启用 render-only 模式",
                        "config.toml enables render-only mode",
                    ),
                ));
            }
            if config.prompt_policy != kiseki_types::PromptPolicy::ManagedTemplate {
                report.push(DoctorCheck::new(
                    "config.prompt",
                    DoctorCheckStatus::Info,
                    match lang {
                        Lang::Zh => format!("当前 Prompt 策略为 {}", config.prompt_policy),
                        Lang::En => format!("prompt policy is {}", config.prompt_policy),
                    },
                ));
            }
        }
        Err(error) => report.push(
            DoctorCheck::new("config.parse", DoctorCheckStatus::Error, error.to_string())
                .with_hint(lang.pick(
                    "请修复或删除 config.toml，随后将恢复默认配置",
                    "fix or delete config.toml; defaults will be used",
                )),
        ),
    }

    // --- state -----------------------------------------------------------
    match state {
        Some(state) => {
            report.push(DoctorCheck::new(
                "state.active",
                DoctorCheckStatus::Ok,
                match lang {
                    Lang::Zh => format!(
                        "当前主题 {} · 档位 {}（第 {} 代）",
                        state.active_theme, state.rendering.profile, state.generation
                    ),
                    Lang::En => format!(
                        "active theme {} at profile {} (generation {})",
                        state.active_theme, state.rendering.profile, state.generation
                    ),
                },
            ));
            match State::read_gen(platform, paths)? {
                Some(generation) if generation == state.generation => {
                    report.push(DoctorCheck::new(
                        "state.gen",
                        DoctorCheckStatus::Ok,
                        match lang {
                            Lang::Zh => format!("state.gen 与状态代数 {generation} 一致"),
                            Lang::En => format!("state.gen matches generation {generation}"),
                        },
                    ))
                }
                Some(generation) => report.push(DoctorCheck::new(
                    "state.gen",
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!(
                            "state.gen 记录为 {generation}，但 state.json 为 {}",
                            state.generation
                        ),
                        Lang::En => format!(
                            "state.gen says {generation} but state.json says {}",
                            state.generation
                        ),
                    },
                )),
                None => report.push(DoctorCheck::new(
                    "state.gen",
                    DoctorCheckStatus::Warning,
                    lang.pick(
                        "缺少 state.gen，Shell 钩子将无法自动刷新",
                        "state.gen is missing; shell hooks will not refresh",
                    ),
                )),
            }
            if state.appearance_mode == kiseki_state::AppearanceMode::Auto
                && state.pairing.dark.is_none()
                && state.pairing.light.is_none()
            {
                report.push(DoctorCheck::new(
                    "state.pairing",
                    DoctorCheckStatus::Warning,
                    lang.pick(
                        "外观模式为 auto，但尚未配置明暗配对主题",
                        "appearance mode is auto but no light/dark pairing is configured",
                    ),
                ));
            }
        }
        None => report.push(DoctorCheck::new(
            "state.load",
            DoctorCheckStatus::Info,
            lang.pick(
                "尚无 state.json；首次运行 `kiseki use` 后将自动创建",
                "no state.json yet; first `kiseki use` will create it",
            ),
        )),
    }

    // --- preview recovery ------------------------------------------------
    if PreviewRecovery::load(platform, paths)?.is_some() {
        if let Some(recovery) = PreviewRecovery::load(platform, paths)? {
            if recovery.is_owner_alive(platform) {
                report.push(DoctorCheck::new(
                    "preview.active",
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!("存在运行中的实时预览会话（pid {}）", recovery.pid),
                        Lang::En => format!("a live preview is running (pid {})", recovery.pid),
                    },
                ));
            } else {
                report.push(
                    DoctorCheck::new(
                        "preview.stale",
                        DoctorCheckStatus::Warning,
                        match lang {
                            Lang::Zh => format!(
                                "pid {} 的预览会话异常退出，下次事务将自动恢复",
                                recovery.pid
                            ),
                            Lang::En => format!(
                                "preview from pid {} crashed; it will be restored on the next transaction",
                                recovery.pid
                            ),
                        },
                    )
                    .with_hint(lang.pick(
                        "运行 `kiseki recover --safe` 立即恢复",
                        "run `kiseki recover --safe` to restore immediately",
                    )),
                );
            }
        }
    }

    // --- lock ------------------------------------------------------------
    if platform.exists(&paths.lock_file()) {
        report.push(
            DoctorCheck::new(
                "lock.present",
                DoctorCheckStatus::Warning,
                match lang {
                    Lang::Zh => format!(
                        "锁文件 {} 存在，可能有另一个 kiseki 进程正在运行",
                        paths.lock_file().display()
                    ),
                    Lang::En => format!(
                        "{} exists; another kiseki process may be running",
                        paths.lock_file().display()
                    ),
                },
            )
            .with_hint(lang.pick(
                "若确认没有其他 kiseki 进程，可运行 `kiseki doctor --fix` 清理过期锁文件",
                "if no kiseki process is running, delete the stale lock file",
            )),
        );
    }

    // --- adapters --------------------------------------------------------
    for adapter in registry.iter() {
        let name = format!("adapter.{}", adapter.id());
        match adapter.detect(env, platform) {
            Ok(detection) => {
                report.push(DoctorCheck::new(
                    format!("{name}.detect"),
                    if detection.installed {
                        DoctorCheckStatus::Ok
                    } else {
                        DoctorCheckStatus::Info
                    },
                    match lang {
                        Lang::Zh => format!(
                            "{}：{}（{}）",
                            adapter.display_name(),
                            if detection.installed {
                                "已安装"
                            } else {
                                "未安装"
                            },
                            detection.path_kind.label()
                        ),
                        Lang::En => format!(
                            "{}: {} ({})",
                            adapter.display_name(),
                            if detection.installed {
                                "installed"
                            } else {
                                "not installed"
                            },
                            detection.path_kind.label()
                        ),
                    },
                ));
                for note in &detection.notes {
                    let status = if note.contains("overrides") {
                        DoctorCheckStatus::Warning
                    } else {
                        DoctorCheckStatus::Info
                    };
                    report.push(DoctorCheck::new(
                        format!("{name}.note"),
                        status,
                        note.clone(),
                    ));
                }
                for (path, kind) in detection.all_config_paths() {
                    if matches!(kind, PathKind::ReadOnlyFile | PathKind::ReadOnlySymlink(_)) {
                        report.push(
                            DoctorCheck::new(
                                format!("{name}.read-only"),
                                DoctorCheckStatus::Warning,
                                match lang {
                                    Lang::Zh => format!(
                                        "{} 为只读，适配器将按 render-only 模式运行",
                                        path.display()
                                    ),
                                    Lang::En => format!(
                                        "{} is read-only; adapter runs render-only",
                                        path.display()
                                    ),
                                },
                            )
                            .with_hint(lang.pick(
                                "请手动添加 render-only 提示中的生成配置引用",
                                "add the generated include from the render-only hint manually",
                            )),
                        );
                    }
                }
            }
            Err(error) => report.push(
                DoctorCheck::new(
                    format!("{name}.detect"),
                    DoctorCheckStatus::Error,
                    error.to_string(),
                )
                .with_hint(lang.pick(
                    "请前往 https://github.com/nerv-base/kiseki-terminal/issues 反馈此问题",
                    "report this at https://github.com/nerv-base/kiseki-terminal/issues",
                )),
            ),
        }
    }

    // --- coding agent diagnostics (RFC-0007 §4.2 & §7) ------------------
    if let Some(agy_settings) = kiseki_adapters::AgyAdapter::settings_path(platform) {
        let agy_present = platform.which("agy").is_some() || platform.exists(&agy_settings);
        if agy_present {
            let mut is_terminal_scheme = false;
            if let Ok(Some(raw)) = platform.read_to_string(&agy_settings) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    is_terminal_scheme = val
                        .get("colorScheme")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s == "terminal");
                }
            }
            if is_terminal_scheme {
                report.push(DoctorCheck::new(
                    "agent.agy.color-scheme",
                    DoctorCheckStatus::Ok,
                    lang.pick(
                        "Antigravity CLI (agy) 已配置 colorScheme = \"terminal\"，可自动透传终端色板与 Shader",
                        "Antigravity CLI (agy) uses colorScheme = \"terminal\" and inherits Kiseki palette & shaders",
                    ),
                ));
            } else {
                report.push(
                    DoctorCheck::new(
                        "agent.agy.color-scheme",
                        DoctorCheckStatus::Info,
                        lang.pick(
                            "检测到 Antigravity CLI (agy)，但未启用 colorScheme = \"terminal\"",
                            "Antigravity CLI (agy) detected without colorScheme = \"terminal\"",
                        ),
                    )
                    .with_hint(match lang {
                        Lang::Zh => format!(
                            "在 {} 中设置 `\"colorScheme\": \"terminal\"`（或运行 `kiseki agent profile on`）以继承终端主题与壁纸",
                            agy_settings.display()
                        ),
                        Lang::En => format!(
                            "set `\"colorScheme\": \"terminal\"` in {} (or run `kiseki agent profile on`) to inherit terminal theme & wallpaper",
                            agy_settings.display()
                        ),
                    }),
                );
            }
        }
    }
    if let (Some(state), Some(cfg)) = (state, loaded_config.as_ref()) {
        let has_opencode = cfg
            .agent_targets
            .as_deref()
            .is_some_and(|list| list.iter().any(|id| id == "opencode"));
        if has_opencode && state.agent.surface_mode == kiseki_types::AgentSurfaceMode::Transparent {
            report.push(DoctorCheck::new(
                "agent.opencode.transparent-modal",
                DoctorCheckStatus::Info,
                lang.pick(
                    "OpenCode 已启用 transparent 透底模式（主画布透明；部分上游版本弹窗遮罩层仍可能显示实心底色）",
                    "OpenCode is using transparent surface mode (main canvas transparent; some upstream versions still render modal backdrops opaque)",
                ),
            ));
        }
    }

    // --- generated artefacts --------------------------------------------
    let generated = platform.list_dir(&paths.generated_dir())?;
    if generated.is_empty() {
        report.push(DoctorCheck::new(
            "generated.empty",
            DoctorCheckStatus::Info,
            lang.pick("尚无已生成的配置产物", "no generated artefacts yet"),
        ));
    } else {
        report.push(DoctorCheck::new(
            "generated.present",
            DoctorCheckStatus::Ok,
            match lang {
                Lang::Zh => format!("已存在 {} 项生成产物", generated.len()),
                Lang::En => format!("{} generated entries", generated.len()),
            },
        ));
    }

    Ok(report)
}

/// Extracts adapter detection for callers that need the raw data.
pub fn detect_adapters(
    platform: &dyn Platform,
    registry: &AdapterRegistry,
    env: &EnvContext,
) -> Vec<(String, Result<DetectionReport>)> {
    registry
        .iter()
        .map(|adapter| (adapter.id().to_string(), adapter.detect(env, platform)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_platform::MockPlatform;
    use kiseki_types::ThemeId;

    fn platform() -> (tempfile::TempDir, MockPlatform) {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        (dir, platform)
    }

    #[test]
    fn fresh_environment_reports_info_not_errors() {
        let (_dir, platform) = platform();
        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            None,
            Ok(Config::default()),
        )
        .unwrap();
        assert!(!report.has_errors(), "{:?}", report.checks);
        assert!(report.count(DoctorCheckStatus::Info) > 0);
        assert!(report.checks.iter().any(|check| check.name == "state.load"));
    }

    #[test]
    fn malformed_config_is_an_error() {
        let (_dir, platform) = platform();
        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            None,
            Err(kiseki_types::KisekiError::State("bad config".to_string())),
        )
        .unwrap();
        assert!(report.has_errors());
        assert!(report
            .items(DoctorCheckStatus::Error)
            .any(|check| check.name == "config.parse"));
    }

    #[test]
    fn stale_preview_and_lock_are_warnings() {
        let (_dir, platform) = platform();
        let paths = platform.paths();
        let state = State::new(ThemeId::new("nerv-eva").unwrap(), "now");
        state.save(&platform, paths).unwrap();
        state.write_gen(&platform, paths).unwrap();
        platform
            .write_preserving_symlinks(&paths.lock_file(), b"pid=1\n")
            .unwrap();
        let recovery = kiseki_state::PreviewRecovery {
            schema_version: 1,
            pid: 999_999,
            started_at: "now".to_string(),
            preview_theme: ThemeId::new("kyoto-sakura").unwrap(),
            previous_state: state.clone(),
        };
        recovery.save(&platform, paths).unwrap();
        platform.set_pid_alive(999_999, false);

        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();
        assert!(report
            .checks
            .iter()
            .any(|check| check.name == "preview.stale"));
        assert!(report
            .checks
            .iter()
            .any(|check| check.name == "lock.present"));
        assert!(report
            .checks
            .iter()
            .any(|check| check.name == "state.gen" && check.status == DoctorCheckStatus::Ok));
    }

    #[test]
    fn wrong_generation_is_reported() {
        let (_dir, platform) = platform();
        let paths = platform.paths();
        let mut state = State::new(ThemeId::new("nerv-eva").unwrap(), "now");
        state.save(&platform, paths).unwrap();
        state.write_gen(&platform, paths).unwrap();
        state.generation = 10;
        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();
        assert!(report
            .checks
            .iter()
            .any(|check| check.name == "state.gen" && check.status == DoctorCheckStatus::Warning));
    }
}
