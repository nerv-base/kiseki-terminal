//! `kiseki doctor` checks (RFC-0001 §3, RFC-0003 §5.1).
//!
//! Doctor is read-only: it never fixes anything unless the CLI explicitly
//! chooses to, which keeps diagnostics safe to run from a rescue TTY.

use std::path::{Path, PathBuf};

use kiseki_adapters::{AdapterRegistry, DetectionReport};
use kiseki_compiler::marker::{has_marker_block, MARKER_BEGIN, MARKER_END};
use kiseki_platform::powershell::{
    probe_execution_policies, profile_matches_edition, CURRENT_USER_REMOTE_SIGNED_COMMAND,
};
use kiseki_platform::{PathKind, Platform};
use kiseki_state::{Config, PreviewRecovery, State};
use kiseki_types::{EnvContext, Lang, OsKind, Result};

use crate::host_text::HostEncoding;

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
    let mut pwsh_detection: Option<DetectionReport> = None;
    for adapter in registry.iter() {
        let name = format!("adapter.{}", adapter.id());
        match adapter.detect(env, platform) {
            Ok(detection) => {
                if adapter.id() == "pwsh" {
                    pwsh_detection = Some(detection.clone());
                }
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

    // --- Windows PowerShell profile & Execution Policy -------------------
    if platform.os() == OsKind::Windows {
        if let Some(detection) = pwsh_detection.as_ref().filter(|d| d.installed) {
            diagnose_windows_powershell(
                &mut report,
                platform,
                env,
                state,
                loaded_config.as_ref(),
                detection,
                lang,
            );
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

struct ProfileInspect {
    path: PathBuf,
    has_marker: bool,
    has_motw: bool,
}

fn inspect_powershell_profile(platform: &dyn Platform, path: &Path) -> ProfileInspect {
    let has_marker = platform
        .read_bytes(path)
        .ok()
        .flatten()
        .and_then(|bytes| HostEncoding::decode(&bytes).ok().map(|(_, text)| text))
        .is_some_and(|text| has_marker_block(&text, MARKER_BEGIN, MARKER_END));
    let has_motw = platform.exists(path) && platform.has_motw(path);
    ProfileInspect {
        path: path.to_path_buf(),
        has_marker,
        has_motw,
    }
}

fn format_path_list(paths: &[&Path]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn diagnose_windows_powershell(
    report: &mut DoctorReport,
    platform: &dyn Platform,
    env: &EnvContext,
    state: Option<&State>,
    loaded_config: Option<&Config>,
    detection: &DetectionReport,
    lang: Lang,
) {
    let is_render_only = loaded_config.is_some_and(|cfg| cfg.render_only) || env.render_only;
    let profiles: Vec<ProfileInspect> = detection
        .all_config_paths()
        .into_iter()
        .map(|(path, _)| inspect_powershell_profile(platform, path))
        .collect();
    let mounted: Vec<&ProfileInspect> = profiles.iter().filter(|p| p.has_marker).collect();
    let unmounted: Vec<&ProfileInspect> = profiles.iter().filter(|p| !p.has_marker).collect();

    let env_ps1 = platform
        .paths()
        .generated(kiseki_compiler::artifact_names::ENV_PS1);
    let env_ps1_motw = platform.exists(&env_ps1) && platform.has_motw(&env_ps1);

    // 1. Diagnose whether Kiseki's marker block is present in PowerShell
    //    profiles first so "haven't run `kiseki init`" is never confused with
    //    an Execution Policy block.
    if is_render_only {
        report.push(
            DoctorCheck::new(
                "adapter.pwsh.profile",
                DoctorCheckStatus::Info,
                lang.pick(
                    "已启用 render-only 模式，Kiseki 未向 PowerShell Profile 写入标记块",
                    "render-only mode is active; Kiseki did not mount into PowerShell profiles",
                ),
            )
            .with_hint(match lang {
                Lang::Zh => format!("手动加载生成脚本：. \"{}\"", env_ps1.display()),
                Lang::En => format!("dot-source manually: . \"{}\"", env_ps1.display()),
            }),
        );
    } else if !profiles.is_empty() {
        if mounted.is_empty() {
            let msg = match (state.is_none(), lang) {
                (true, Lang::Zh) => "PowerShell Profile 中尚无 Kiseki 标记块（尚未运行 `kiseki init`），新开窗口不会加载配置；这不是 Execution Policy 问题".to_string(),
                (true, Lang::En) => "PowerShell profile does not contain the Kiseki marker block yet (`kiseki init` has not been run); new windows will not load Kiseki — this is not an Execution Policy issue".to_string(),
                (false, Lang::Zh) => "PowerShell Profile 中未找到 Kiseki 标记块，新开窗口不会加载配置".to_string(),
                (false, Lang::En) => "PowerShell profile is missing the Kiseki marker block; new windows will not load Kiseki".to_string(),
            };
            report.push(
                DoctorCheck::new("adapter.pwsh.profile", DoctorCheckStatus::Warning, msg)
                    .with_hint(lang.pick(
                        "运行 `kiseki init` 将 Kiseki 标记块写入 PowerShell Profile",
                        "Run `kiseki init` to write the Kiseki marker block into your PowerShell profile",
                    )),
            );
        } else if !unmounted.is_empty() {
            let missing_paths: Vec<&Path> = unmounted.iter().map(|p| p.path.as_path()).collect();
            let list = format_path_list(&missing_paths);
            report.push(
                DoctorCheck::new(
                    "adapter.pwsh.profile",
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!("以下 PowerShell Profile 缺少 Kiseki 标记块：{list}"),
                        Lang::En => format!("PowerShell profile missing the Kiseki marker block: {list}"),
                    },
                )
                .with_hint(lang.pick(
                    "运行 `kiseki init` 为所有检测到的 PowerShell Profile 写入标记块",
                    "Run `kiseki init` to install the Kiseki marker block into all detected PowerShell profiles",
                )),
            );
        } else {
            let ok_paths: Vec<&Path> = mounted.iter().map(|p| p.path.as_path()).collect();
            let list = format_path_list(&ok_paths);
            report.push(DoctorCheck::new(
                "adapter.pwsh.profile",
                DoctorCheckStatus::Ok,
                match lang {
                    Lang::Zh => format!("PowerShell Profile 已包含 Kiseki 标记块（{list}）"),
                    Lang::En => {
                        format!("PowerShell profile contains the Kiseki marker block ({list})")
                    }
                },
            ));
        }
    }

    // 2. Probe `powershell.exe` and `pwsh.exe` Execution Policy separately via
    //    `Get-ExecutionPolicy -List`, and check MOTW (`Zone.Identifier`) on
    //    matching profiles and `generated/env.ps1`.
    for probe in probe_execution_policies(platform) {
        let edition = probe.edition;
        let check_name = format!("adapter.pwsh.execution-policy.{}", edition.id());
        let (effective, scope) = probe.policies.effective_persistent();
        let edition_mounted = is_render_only
            || mounted
                .iter()
                .any(|p| profile_matches_edition(&p.path, edition));

        let mut motw_files: Vec<&Path> = profiles
            .iter()
            .filter(|p| p.has_motw && profile_matches_edition(&p.path, edition))
            .map(|p| p.path.as_path())
            .collect();
        if env_ps1_motw {
            motw_files.push(env_ps1.as_path());
        }

        if !edition_mounted {
            // Do not misdiagnose a missing marker block (pre-init) as an
            // Execution Policy failure; surface policy state as Info only.
            if probe.policies.is_gpo_locked() {
                report.push(
                    DoctorCheck::new(
                        check_name,
                        DoctorCheckStatus::Info,
                        match lang {
                            Lang::Zh => format!(
                                "{} 当前被组策略（{}）锁定为 {}；待运行 `kiseki init` 后新窗口仍会被组策略拦截",
                                edition.display_name(),
                                scope.as_str(),
                                effective.as_str(),
                            ),
                            Lang::En => format!(
                                "{} is locked to {} by Group Policy ({}); once `kiseki init` mounts your profile, new windows will still be blocked by Group Policy",
                                edition.display_name(),
                                effective.as_str(),
                                scope.as_str(),
                            ),
                        },
                    )
                    .with_hint(match lang {
                        Lang::Zh => format!(
                            "组策略锁定后无法通过 CurrentUser 覆盖，请使用进程级命令（不要加 -NoProfile）：{}",
                            edition.bypass_command()
                        ),
                        Lang::En => format!(
                            "CurrentUser cannot override Group Policy; use process-level override without -NoProfile: {}",
                            edition.bypass_command()
                        ),
                    }),
                );
            } else if probe.policies.can_fix_with_current_user() {
                report.push(
                    DoctorCheck::new(
                        check_name,
                        DoctorCheckStatus::Info,
                        match lang {
                            Lang::Zh => format!(
                                "{} 当前执行策略为 {}（来源：{}）；Profile 尚未挂载，待运行 `kiseki init` 后还需放开 CurrentUser 执行策略",
                                edition.display_name(),
                                effective.as_str(),
                                scope.as_str(),
                            ),
                            Lang::En => format!(
                                "{} execution policy is {} (scope: {}); profile is not mounted yet, and after `kiseki init` you will also need CurrentUser RemoteSigned",
                                edition.display_name(),
                                effective.as_str(),
                                scope.as_str(),
                            ),
                        },
                    )
                    .with_hint(match lang {
                        Lang::Zh => format!(
                            "先运行 `kiseki init`；若需允许新窗口加载，在 {} 中运行 `{}`（仅当前用户，无需管理员）",
                            edition.exe_name(),
                            CURRENT_USER_REMOTE_SIGNED_COMMAND,
                        ),
                        Lang::En => format!(
                            "Run `kiseki init` first, then run `{}` in {} (CurrentUser only, no admin required)",
                            CURRENT_USER_REMOTE_SIGNED_COMMAND,
                            edition.exe_name(),
                        ),
                    }),
                );
            } else if probe.policies.blocks_motw_scripts() && !motw_files.is_empty() {
                let list = format_path_list(&motw_files);
                report.push(
                    DoctorCheck::new(
                        check_name,
                        DoctorCheckStatus::Info,
                        match lang {
                            Lang::Zh => format!(
                                "{} 执行策略为 RemoteSigned，以下已有文件带有网络标记（Zone.Identifier）：{}",
                                edition.display_name(),
                                list,
                            ),
                            Lang::En => format!(
                                "{} execution policy is RemoteSigned; existing files carry Mark of the Web (Zone.Identifier): {}",
                                edition.display_name(),
                                list,
                            ),
                        },
                    )
                    .with_hint(match lang {
                        Lang::Zh => format!(
                            "运行 `kiseki init` 会自动清除网络标记，或手动执行 `Unblock-File \"{}\"`",
                            motw_files[0].display()
                        ),
                        Lang::En => format!(
                            "Running `kiseki init` clears Mark of the Web automatically, or run `Unblock-File \"{}\"`",
                            motw_files[0].display()
                        ),
                    }),
                );
            } else {
                report.push(DoctorCheck::new(
                    check_name,
                    DoctorCheckStatus::Ok,
                    match lang {
                        Lang::Zh => format!(
                            "{} 执行策略为 {}（来源：{}），允许加载本地脚本",
                            edition.display_name(),
                            effective.as_str(),
                            scope.as_str(),
                        ),
                        Lang::En => format!(
                            "{} execution policy is {} (scope: {}); local scripts are allowed",
                            edition.display_name(),
                            effective.as_str(),
                            scope.as_str(),
                        ),
                    },
                ));
            }
            continue;
        }

        if probe.policies.is_gpo_locked() {
            report.push(
                DoctorCheck::new(
                    check_name,
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!(
                            "{} 执行策略被组策略（{}）锁定为 {}：Kiseki 标记块已写入，但新开窗口不会加载 Profile 与 env.ps1（CurrentUser 策略无法覆盖组策略）",
                            edition.display_name(),
                            scope.as_str(),
                            effective.as_str(),
                        ),
                        Lang::En => format!(
                            "{} execution policy is locked to {} by Group Policy ({}): Kiseki marker block is written, but new windows will not load your profile or env.ps1 (CurrentUser cannot override Group Policy)",
                            edition.display_name(),
                            effective.as_str(),
                            scope.as_str(),
                        ),
                    },
                )
                .with_hint(match lang {
                    Lang::Zh => format!(
                        "请使用进程级命令启动（不要加 -NoProfile，否则个人 Profile 不会加载）：{}",
                        edition.bypass_command()
                    ),
                    Lang::En => format!(
                        "Use a process-level workaround (do NOT add -NoProfile, or your profile will not load): {}",
                        edition.bypass_command()
                    ),
                }),
            );
        } else if probe.policies.can_fix_with_current_user() {
            report.push(
                DoctorCheck::new(
                    check_name,
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!(
                            "{} 执行策略为 {}（来源：{}）：Kiseki 标记块已写入，但新开窗口不会加载 Profile 与 env.ps1",
                            edition.display_name(),
                            effective.as_str(),
                            scope.as_str(),
                        ),
                        Lang::En => format!(
                            "{} execution policy is {} (scope: {}): Kiseki marker block is written, but new windows will not load your profile or env.ps1",
                            edition.display_name(),
                            effective.as_str(),
                            scope.as_str(),
                        ),
                    },
                )
                .with_hint(match lang {
                    Lang::Zh => format!(
                        "仅修改当前用户策略（无需管理员，不改系统级策略）：在 {} 中运行 `{}`；或使用进程级启动（不带 -NoProfile）：`{}`",
                        edition.exe_name(),
                        CURRENT_USER_REMOTE_SIGNED_COMMAND,
                        edition.bypass_command(),
                    ),
                    Lang::En => format!(
                        "Update CurrentUser policy only (no admin required): run `{}` in {}; or use process-level `{}` (without -NoProfile)",
                        CURRENT_USER_REMOTE_SIGNED_COMMAND,
                        edition.exe_name(),
                        edition.bypass_command(),
                    ),
                }),
            );
        } else if probe.policies.blocks_motw_scripts() && !motw_files.is_empty() {
            let list = format_path_list(&motw_files);
            report.push(
                DoctorCheck::new(
                    check_name,
                    DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!(
                            "{} 执行策略为 RemoteSigned，但以下文件带有网络标记（Zone.Identifier / MOTW），新开窗口不会加载：{}",
                            edition.display_name(),
                            list,
                        ),
                        Lang::En => format!(
                            "{} execution policy is RemoteSigned, but these files carry Mark of the Web (Zone.Identifier) and will not load in new windows: {}",
                            edition.display_name(),
                            list,
                        ),
                    },
                )
                .with_hint(match lang {
                    Lang::Zh => format!(
                        "运行 `Unblock-File \"{}\"`（或运行 `kiseki doctor --fix` / 重新运行 `kiseki init`）以清除网络标记",
                        motw_files[0].display()
                    ),
                    Lang::En => format!(
                        "Run `Unblock-File \"{}\"` (or `kiseki doctor --fix` / rerun `kiseki init`) to clear Mark of the Web",
                        motw_files[0].display()
                    ),
                }),
            );
        } else {
            report.push(DoctorCheck::new(
                check_name,
                DoctorCheckStatus::Ok,
                match lang {
                    Lang::Zh => format!(
                        "{} 执行策略为 {}（来源：{}），文件无网络标记，新窗口可正常加载配置",
                        edition.display_name(),
                        effective.as_str(),
                        scope.as_str(),
                    ),
                    Lang::En => format!(
                        "{} execution policy is {} (scope: {}) with no Mark of the Web; new windows will load normally",
                        edition.display_name(),
                        effective.as_str(),
                        scope.as_str(),
                    ),
                },
            ));
        }
    }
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

    fn windows_pwsh_platform() -> (tempfile::TempDir, MockPlatform, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::Windows);
        let home = dir.path().join("home");
        platform.set_env("USERPROFILE", &home.to_string_lossy());
        let ps51_profile = home
            .join("Documents")
            .join("WindowsPowerShell")
            .join("Microsoft.PowerShell_profile.ps1");
        let ps7_profile = home
            .join("Documents")
            .join("PowerShell")
            .join("Microsoft.PowerShell_profile.ps1");
        (dir, platform, ps51_profile, ps7_profile)
    }

    #[test]
    fn pwsh_pre_init_diagnoses_missing_marker_block_not_execution_policy() {
        let (_dir, platform, _ps51, _ps7) = windows_pwsh_platform();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_command_output(
            "powershell.exe",
            kiseki_platform::CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=Undefined\nLocalMachine=Restricted\nEffective=Restricted\n",
                "",
            ),
        );

        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            None,
            Ok(Config::default()),
        )
        .unwrap();

        let profile_check = report
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.profile")
            .expect("adapter.pwsh.profile check present");
        assert_eq!(profile_check.status, DoctorCheckStatus::Warning);
        assert!(profile_check.message.contains("kiseki init"));

        // Must NOT misreport as a Warning blaming Execution Policy before init.
        let policy_check = report
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.execution-policy.powershell")
            .expect("execution-policy check present");
        assert_eq!(policy_check.status, DoctorCheckStatus::Info);
    }

    #[test]
    fn pwsh_restricted_without_gpo_warns_with_current_user_command() {
        let (_dir, platform, ps51, _ps7) = windows_pwsh_platform();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_command_output(
            "powershell.exe",
            kiseki_platform::CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=Undefined\nLocalMachine=Restricted\nEffective=Restricted\n",
                "",
            ),
        );
        platform
            .write_preserving_symlinks(
                &ps51,
                format!("{MARKER_BEGIN}\n# hook\n{MARKER_END}\n").as_bytes(),
            )
            .unwrap();
        let state = State::new(ThemeId::new("nerv-eva").unwrap(), "now");

        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();

        let profile_check = report
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.profile")
            .unwrap();
        assert_eq!(profile_check.status, DoctorCheckStatus::Ok);

        let policy_check = report
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.execution-policy.powershell")
            .unwrap();
        assert_eq!(policy_check.status, DoctorCheckStatus::Warning);
        assert!(policy_check.message.contains("Restricted"));
        let hint = policy_check.hint.as_deref().unwrap();
        assert!(hint.contains("Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"));
        assert!(!hint.contains("LocalMachine"));
        assert!(!hint.contains("MachinePolicy"));
        assert!(!hint.contains("Bypass -NoProfile"));
        assert!(!hint.contains("powershell.exe -NoProfile"));
    }

    #[test]
    fn pwsh_gpo_locked_restricted_gives_only_process_bypass_without_noprofile() {
        let (_dir, platform, ps51, _ps7) = windows_pwsh_platform();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_command_output(
            "powershell.exe",
            kiseki_platform::CommandOutput::new(
                0,
                "MachinePolicy=Restricted\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=RemoteSigned\nLocalMachine=RemoteSigned\nEffective=Restricted\n",
                "",
            ),
        );
        platform
            .write_preserving_symlinks(
                &ps51,
                format!("{MARKER_BEGIN}\n# hook\n{MARKER_END}\n").as_bytes(),
            )
            .unwrap();
        let state = State::new(ThemeId::new("nerv-eva").unwrap(), "now");

        let report = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();

        let policy_check = report
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.execution-policy.powershell")
            .unwrap();
        assert_eq!(policy_check.status, DoctorCheckStatus::Warning);
        assert!(policy_check.message.contains("MachinePolicy"));
        let hint = policy_check.hint.as_deref().unwrap();
        assert!(hint.contains("powershell.exe -ExecutionPolicy Bypass"));
        assert!(!hint.contains("Set-ExecutionPolicy"));
        assert!(!hint.contains("Bypass -NoProfile"));
        assert!(!hint.contains("powershell.exe -NoProfile"));
    }

    #[test]
    fn pwsh_remote_signed_with_motw_warns_and_without_motw_is_ok() {
        let (_dir, platform, _ps51, ps7) = windows_pwsh_platform();
        platform.set_env("KISEKI_WHICH_pwsh", "pwsh.exe");
        platform.set_command_output(
            "pwsh.exe",
            kiseki_platform::CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=RemoteSigned\nLocalMachine=Undefined\nEffective=RemoteSigned\n",
                "",
            ),
        );
        platform
            .write_preserving_symlinks(
                &ps7,
                format!("{MARKER_BEGIN}\n# hook\n{MARKER_END}\n").as_bytes(),
            )
            .unwrap();
        let env_ps1 = platform
            .paths()
            .generated(kiseki_compiler::artifact_names::ENV_PS1);
        platform
            .write_preserving_symlinks(&env_ps1, b"# env.ps1\n")
            .unwrap();
        let state = State::new(ThemeId::new("nerv-eva").unwrap(), "now");

        // Clean PS 7 RemoteSigned with no MOTW => Ok, no hint.
        let clean = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();
        let clean_check = clean
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.execution-policy.pwsh")
            .unwrap();
        assert_eq!(clean_check.status, DoctorCheckStatus::Ok);
        assert!(clean_check.hint.is_none());

        // Add MOTW to env.ps1 => Warning with Unblock-File hint.
        platform.set_motw(&env_ps1, true);
        let blocked = doctor(
            &platform,
            &AdapterRegistry::milestone1(),
            &EnvContext::local(),
            Some(&state),
            Ok(Config::default()),
        )
        .unwrap();
        let blocked_check = blocked
            .checks
            .iter()
            .find(|c| c.name == "adapter.pwsh.execution-policy.pwsh")
            .unwrap();
        assert_eq!(blocked_check.status, DoctorCheckStatus::Warning);
        assert!(blocked_check.message.contains("Zone.Identifier"));
        assert!(blocked_check
            .hint
            .as_deref()
            .unwrap()
            .contains("Unblock-File"));
    }
}
