use std::path::{Path, PathBuf};

use kiseki_compiler::artifact_names;
use kiseki_platform::{KisekiPaths, PathKind, Platform, ReloadOutcome};
use kiseki_types::{CapabilityFlags, Diagnostic, EnvContext, OsKind, Result};

use super::{plan_agent_drop_in_theme, plan_drop_in_unhook};
use crate::agent_settings::{patch_agent_setting, AgentSettingsFormat};
use crate::{
    Adapter, AdapterKind, AdapterPlan, DetectionReport, FileOperation, IntegrationTier,
    PlanContext, ValidationReport,
};

/// Key every native agent reads to select its active theme.
///
/// All three hosts spell it the same way, so it is a module constant instead
/// of a per-agent field; the per-agent difference is the file it lives in.
const ACTIVATION_KEY: &str = "theme";

/// Value written into [`ACTIVATION_KEY`].
///
/// The plain id is used on purpose: the compiled artifact already carries the
/// right `appearance`, so the appearance-locking `id/light` / `id/dark` form
/// (which MiniMax Code supports but is less certain about) is not needed.
const ACTIVATION_VALUE: &str = "kiseki";

pub(crate) struct NativeThemeAdapter {
    id: &'static str,
    name: &'static str,
    command: &'static str,
    root: fn(&dyn Platform) -> Option<PathBuf>,
    theme_file: &'static str,
    /// Host settings file that selects the active theme, relative to `root`.
    settings_file: &'static str,
    /// Format of [`Self::settings_file`].
    settings_format: AgentSettingsFormat,
    artifact: &'static str,
    watches_theme: bool,
    hint: &'static str,
}

impl NativeThemeAdapter {
    pub(crate) const KIMI: Self = Self {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        root: |platform| {
            platform
                .env_var("KIMI_CODE_HOME")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .or_else(|| Some(platform.home_dir()?.join(".kimi-code")))
        },
        theme_file: "themes/kiseki.json",
        settings_file: "tui.toml",
        settings_format: AgentSettingsFormat::Toml,
        artifact: artifact_names::AGENTS_KIMI_JSON,
        watches_theme: false,
        hint: "Select `Custom: kiseki` in `/theme`; refresh the active theme with `/reload-tui`",
    };

    pub(crate) const MINIMAX_CODE: Self = Self {
        id: "minimax-code",
        name: "MiniMax Code",
        command: "mcode",
        root: |platform| {
            env_path(platform, "MINIMAX_DATA_DIR")
                .or_else(|| env_path(platform, "MAVIS_DATA_DIR"))
                .or_else(|| Some(platform.home_dir()?.join(".minimax")))
        },
        theme_file: "tui/themes/kiseki.json",
        settings_file: "tui/tui-settings.json",
        settings_format: AgentSettingsFormat::Json,
        artifact: artifact_names::AGENTS_MINIMAX_CODE_JSON,
        watches_theme: true,
        hint: "Select `kiseki` in `/theme`; MiniMax Code watches the custom theme directory",
    };

    pub(crate) const STEPCODE: Self = Self {
        id: "stepcode",
        name: "StepCode",
        command: "step",
        root: step_agent_dir,
        theme_file: "themes/kiseki.json",
        settings_file: "settings.json",
        settings_format: AgentSettingsFormat::Json,
        artifact: artifact_names::AGENTS_STEPCODE_JSON,
        watches_theme: true,
        hint: "Select `kiseki` in `/settings` under Theme, or launch `step --use-theme kiseki`; StepCode watches the active theme",
    };
}

impl NativeThemeAdapter {
    /// The host settings file recorded by `detect()`.
    ///
    /// `plan()` and `plan_unhook()` receive no `Platform`, so the settings
    /// path (and its [`PathKind`]) has to come from the detection report.
    fn settings_entry<'a>(
        &self,
        detection: &'a DetectionReport,
    ) -> Option<(&'a Path, &'a PathKind)> {
        detection
            .extra_config_paths
            .iter()
            .find(|(path, _)| path.ends_with(self.settings_file))
            .map(|(path, kind)| (path.as_path(), kind))
    }

    /// Why the activation key must not be written, or `None` when the write is
    /// safe to plan.
    ///
    /// Mirrors the Gemini CLI gate — host writes must be allowed in this
    /// environment and the path must be writable — and additionally requires
    /// the theme drop-in to actually be planned, so a degraded drop-in never
    /// leaves the host pointing at a theme file that was not installed.
    fn activation_blocker(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        settings: &Path,
        settings_kind: &PathKind,
        drop_in_planned: bool,
    ) -> Option<String> {
        if !ctx.options.host_writes_allowed(ctx.env) {
            return Some("host writes are suppressed in this environment".to_string());
        }
        if !drop_in_planned {
            return Some(format!(
                "the theme drop-in was not written ({})",
                detection.path_kind.label()
            ));
        }
        if !settings_kind.is_writable() {
            return Some(settings_kind.label().to_string());
        }
        self.settings_patch_blocker(settings)
    }

    /// Dry-runs the activation patch against the settings file as it is on
    /// disk.
    ///
    /// `patch_agent_setting` rewrites TOML line by line and refuses arrays,
    /// inline tables and multi-line values; a user file we cannot rewrite
    /// safely must degrade to render-only with a diagnostic instead of failing
    /// the transaction when the patch is applied.
    fn settings_patch_blocker(&self, settings: &Path) -> Option<String> {
        self.patch_dry_run_blocker(settings, Some(&activation_value()), None)
    }

    /// Dry-runs a settings patch, returning why it must not be planned.
    fn patch_dry_run_blocker(
        &self,
        settings: &Path,
        value: Option<&serde_json::Value>,
        expect: Option<&serde_json::Value>,
    ) -> Option<String> {
        let original = match kiseki_platform::fs::read_to_string(settings) {
            Ok(Some(text)) => text,
            // A missing file is created by the patch (empty document).
            Ok(None) => String::new(),
            Err(error) => return Some(format!("it could not be read ({error})")),
        };
        if !original.trim().is_empty() {
            if let Some(error) = settings_parse_error(&original, self.settings_format) {
                return Some(format!(
                    "it is not valid {} ({error})",
                    self.settings_format.as_str()
                ));
            }
        }
        match patch_agent_setting(
            &original,
            self.settings_format,
            &activation_path(),
            value,
            expect,
        ) {
            Err(error) => Some(format!("`{ACTIVATION_KEY}` cannot be rewritten ({error})")),
            Ok(patched) => settings_parse_error(&patched, self.settings_format)
                .map(|error| format!("rewriting `{ACTIVATION_KEY}` would corrupt it ({error})")),
        }
    }

    /// Appends the activation key write to `plan`, or degrades the plan to
    /// render-only with an informative diagnostic naming the file and the key.
    fn plan_activation(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        plan: &mut AdapterPlan,
    ) {
        let Some((settings, settings_kind)) = self.settings_entry(detection) else {
            return;
        };
        let drop_in_planned = plan
            .host_writes()
            .any(|operation| matches!(operation, FileOperation::WriteHostFile { .. }));
        let blocker =
            self.activation_blocker(ctx, detection, settings, settings_kind, drop_in_planned);
        match blocker {
            None => {
                plan.push(FileOperation::PatchAgentSetting {
                    target: settings.to_path_buf(),
                    format: self.settings_format,
                    path: activation_path(),
                    value: Some(activation_value()),
                    expect: Some(activation_value()),
                });
            }
            Some(reason) => {
                plan.render_only = true;
                plan.diagnostic(
                    Diagnostic::info(
                        format!("adapter.{}.settings-activation-skipped", self.id),
                        format!(
                            "{} was left untouched ({reason}); set {} in it by hand to activate the theme",
                            settings.display(),
                            self.activation_snippet()
                        ),
                    )
                    .with_hint(self.hint),
                );
            }
        }
    }

    /// Removal op for the activation key, guarded by the value we write so a
    /// theme the user picked afterwards is never removed.
    fn activation_removal(&self, settings: &Path) -> FileOperation {
        FileOperation::PatchAgentSetting {
            target: settings.to_path_buf(),
            format: self.settings_format,
            path: activation_path(),
            value: None,
            expect: Some(activation_value()),
        }
    }

    /// Format-aware spelling of the activation key, for diagnostics.
    fn activation_snippet(&self) -> String {
        match self.settings_format {
            AgentSettingsFormat::Toml => format!("{ACTIVATION_KEY} = \"{ACTIVATION_VALUE}\""),
            AgentSettingsFormat::Json => format!("\"{ACTIVATION_KEY}\": \"{ACTIVATION_VALUE}\""),
        }
    }

    /// Appends the activation key removal to an unhook plan, but only for a
    /// settings file that exists: unhook must never create one.
    fn plan_unhook_activation(&self, detection: &DetectionReport, plan: &mut AdapterPlan) {
        let Some((settings, settings_kind)) = self.settings_entry(detection) else {
            return;
        };
        if *settings_kind == PathKind::Missing {
            return;
        }
        match self.patch_dry_run_blocker(settings, None, Some(&activation_value())) {
            None => {
                plan.push(self.activation_removal(settings));
            }
            Some(reason) => {
                plan.diagnostic(
                    Diagnostic::info(
                        format!("adapter.{}.settings-unhook-skipped", self.id),
                        format!(
                            "{} was left untouched ({reason}); remove {} from it by hand to drop the theme",
                            settings.display(),
                            self.activation_snippet()
                        ),
                    )
                    .with_hint(self.hint),
                );
            }
        }
    }
}

/// Path of the activation key inside the host settings file.
fn activation_path() -> Vec<String> {
    vec![ACTIVATION_KEY.to_string()]
}

/// Value written into (and expected when removing) the activation key.
fn activation_value() -> serde_json::Value {
    serde_json::Value::String(ACTIVATION_VALUE.to_string())
}

/// Parses a settings document with its own format, returning the parse error
/// when it is not valid.
fn settings_parse_error(text: &str, format: AgentSettingsFormat) -> Option<String> {
    match format {
        AgentSettingsFormat::Json => {
            match jsonc_parser::parse_to_serde_value::<serde_json::Value>(
                text,
                &jsonc_parser::ParseOptions::default(),
            ) {
                Ok(value) if value.is_object() => None,
                Ok(_) => Some("the document is not a JSON object".to_string()),
                Err(error) => Some(error.to_string()),
            }
        }
        AgentSettingsFormat::Toml => toml::from_str::<toml::Table>(text)
            .err()
            .map(|error| error.to_string()),
    }
}

fn env_path(platform: &dyn Platform, key: &str) -> Option<PathBuf> {
    let value = platform.env_var(key)?;
    let path = value.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn step_agent_dir(platform: &dyn Platform) -> Option<PathBuf> {
    if let Some(dir) = env_path(platform, "STEP_CODING_AGENT_DIR") {
        return match dir.strip_prefix("~") {
            Ok(suffix) => Some(platform.home_dir()?.join(suffix)),
            Err(_) => Some(dir),
        };
    }
    let home = env_path(platform, "HOME").or_else(|| platform.home_dir())?;
    let config_dir =
        env_path(platform, "STEPCODE_CONFIG_DIR").unwrap_or_else(|| PathBuf::from(".stepcode"));
    Some(home.join(config_dir).join("agent"))
}

fn launcher_installed(platform: &dyn Platform, command: &str) -> bool {
    let launcher = platform.which(command);
    if command != "step" {
        return launcher.is_some();
    }
    // Smallstep 也提供 step 命令，因此需要核对安装目录或 StepCode 专属资源。
    let launcher_dir = launcher.as_deref().and_then(Path::parent);
    let install_dir = env_path(platform, "STEP_INSTALL_DIR")
        .or_else(|| Some(platform.home_dir()?.join(".stepcode/bin")));
    let filename = if platform.os() == OsKind::Windows {
        "step.exe"
    } else {
        "step"
    };
    install_dir.is_some_and(|dir| {
        launcher_dir == Some(dir.as_path()) || platform.exists(&dir.join(filename))
    }) || launcher_dir.is_some_and(|dir| platform.exists(&dir.join("theme/step-blue.json")))
}

impl Adapter for NativeThemeAdapter {
    fn id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.name
    }

    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }

    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let root = (self.root)(platform);
        let config_path = root.as_ref().map(|dir| dir.join(self.theme_file));
        // `plan()` has no platform, so the settings file (and its kind) has to
        // be discovered here. `config_path` stays on the theme drop-in.
        let settings_path = root.as_ref().map(|dir| dir.join(self.settings_file));
        let installed = root.is_some_and(|dir| platform.exists(&dir))
            || launcher_installed(platform, self.command);
        let mut report = DetectionReport::not_installed(self.hint);
        if let Some(path) = &config_path {
            report.path_kind = platform.inspect(path);
        }
        if let Some(path) = settings_path {
            let kind = platform.inspect(&path);
            report.extra_config_paths.push((path, kind));
        }
        report.installed = installed;
        report.config_path = config_path;
        Ok(report)
    }

    fn capabilities(&self, _: &DetectionReport, _: &EnvContext) -> CapabilityFlags {
        let mut flags = CapabilityFlags::TRUECOLOR;
        if self.watches_theme {
            flags |= CapabilityFlags::HOT_RELOAD_WATCH;
        }
        flags
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_agent_drop_in_theme(self.id, self.artifact, ctx, detection, self.hint);
        // Activation follows the drop-in: an adapter that was not opted in
        // keeps its empty plan, exactly like Gemini CLI.
        if ctx.options.allows_agent_host_write(self.id) {
            self.plan_activation(ctx, detection, &mut plan);
        }
        Ok(plan)
    }

    fn validate(&self, plan: &AdapterPlan, _: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == self.artifact
                && !serde_json::from_str::<serde_json::Value>(content)
                    .is_ok_and(|theme| theme["name"] == "kiseki" && theme["colors"].is_object())
            {
                report.push(Diagnostic::error(
                    format!("adapter.{}.invalid-theme", self.id),
                    format!("generated/{path} must contain a `kiseki` theme with a colors object"),
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _: &DetectionReport,
        _: CapabilityFlags,
        _: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        let detail = self.hint.to_string();
        Ok(if self.watches_theme {
            ReloadOutcome::AutoReload { detail }
        } else {
            ReloadOutcome::Skipped { detail }
        })
    }

    fn plan_unhook(&self, detection: &DetectionReport, _: &KisekiPaths) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id, detection);
        self.plan_unhook_activation(detection, &mut plan);
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlanOptions;
    use kiseki_compiler::{compile, ArtifactMap, CompileInput, CompileOptions};
    use kiseki_platform::MockPlatform;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::{DiagnosticSeverity, RenderingProfile};
    use serde_json::json;

    /// Root override env var, settings file relative to the root, its format,
    /// and the adapter under test. The settings paths are spelled out here on
    /// purpose so the tests assert the contract, not the adapter's own field.
    const AGENTS: [(&str, &str, AgentSettingsFormat, NativeThemeAdapter); 3] = [
        (
            "KIMI_CODE_HOME",
            "tui.toml",
            AgentSettingsFormat::Toml,
            NativeThemeAdapter::KIMI,
        ),
        (
            "MINIMAX_DATA_DIR",
            "tui/tui-settings.json",
            AgentSettingsFormat::Json,
            NativeThemeAdapter::MINIMAX_CODE,
        ),
        (
            "STEP_CODING_AGENT_DIR",
            "settings.json",
            AgentSettingsFormat::Json,
            NativeThemeAdapter::STEPCODE,
        ),
    ];

    struct Fixture {
        _dir: tempfile::TempDir,
        platform: MockPlatform,
        root: PathBuf,
        theme: ResolvedTheme,
        artifacts: ArtifactMap,
    }

    fn resolved_theme() -> ResolvedTheme {
        let pack = ThemePack {
            manifest: serde_json::from_str(include_str!(
                "../../../../themes/nerv-eva/manifest.json"
            ))
            .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        };
        ResolvedTheme::from_pack(&pack, RenderingProfile::Static)
    }

    fn fixture(adapter: &NativeThemeAdapter, override_key: &str) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let root = dir.path().join(adapter.id);
        std::fs::create_dir_all(&root).unwrap();
        platform.set_env(override_key, root.to_str().unwrap());
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        Fixture {
            _dir: dir,
            platform,
            root,
            theme,
            artifacts: output.artifacts,
        }
    }

    fn opt_in(adapter: &NativeThemeAdapter) -> PlanOptions {
        PlanOptions {
            agent_targets: vec![adapter.id.to_string()],
            ..PlanOptions::default()
        }
    }

    fn context<'a>(
        fixture: &'a Fixture,
        options: &'a PlanOptions,
        env: &'a EnvContext,
    ) -> PlanContext<'a> {
        PlanContext {
            theme: &fixture.theme,
            artifacts: &fixture.artifacts,
            options,
            env,
            paths: fixture.platform.paths(),
        }
    }

    /// One `PatchAgentSetting` operation, flattened for comparison.
    #[derive(Debug, PartialEq)]
    struct Activation {
        target: PathBuf,
        format: AgentSettingsFormat,
        path: Vec<String>,
        value: Option<serde_json::Value>,
        expect: Option<serde_json::Value>,
    }

    fn activations(plan: &AdapterPlan) -> Vec<Activation> {
        plan.operations
            .iter()
            .filter_map(|operation| match operation {
                FileOperation::PatchAgentSetting {
                    target,
                    format,
                    path,
                    value,
                    expect,
                } => Some(Activation {
                    target: target.clone(),
                    format: *format,
                    path: path.clone(),
                    value: value.clone(),
                    expect: expect.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    fn skipped_diagnostic<'a>(
        plan: &'a AdapterPlan,
        adapter: &NativeThemeAdapter,
    ) -> &'a Diagnostic {
        let code = format!("adapter.{}.settings-activation-skipped", adapter.id);
        plan.diagnostics
            .items
            .iter()
            .find(|item| item.code == code)
            .unwrap_or_else(|| panic!("missing {code} diagnostic"))
    }

    #[test]
    fn activation_writes_each_hosts_own_theme_key() {
        let env = EnvContext::local();
        for (override_key, settings_file, format, adapter) in &AGENTS {
            let fixture = fixture(adapter, override_key);
            let options = opt_in(adapter);
            let settings = fixture.root.join(settings_file);
            let detection = adapter.detect(&env, &fixture.platform).unwrap();

            // `config_path` keeps pointing at the theme drop-in; the settings
            // file is discovered by `detect()` because `plan()` has no platform.
            assert_eq!(
                detection.config_path,
                Some(fixture.root.join(adapter.theme_file))
            );
            assert_eq!(
                detection.extra_config_paths,
                vec![(settings.clone(), PathKind::Missing)]
            );

            let caps = adapter.capabilities(&detection, &env);
            let plan = adapter
                .plan(&context(&fixture, &options, &env), &detection, caps)
                .unwrap();
            assert!(!plan.render_only, "{settings_file}");
            assert!(!adapter
                .validate(&plan, &fixture.platform)
                .unwrap()
                .has_fatal());
            assert_eq!(
                activations(&plan),
                vec![Activation {
                    target: settings.clone(),
                    format: *format,
                    path: vec!["theme".to_string()],
                    value: Some(json!("kiseki")),
                    expect: Some(json!("kiseki")),
                }],
                "{settings_file}"
            );

            // An existing settings file with unrelated keys still activates,
            // and the patch keeps the other keys.
            std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
            let original = match format {
                AgentSettingsFormat::Toml => "tuiMode = \"dark\"\ntheme = \"dark\"\n",
                AgentSettingsFormat::Json => {
                    "{\n  \"tuiMode\": \"dark\",\n  \"theme\": \"dark\"\n}\n"
                }
            };
            std::fs::write(&settings, original).unwrap();
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            assert_eq!(
                detection.extra_config_paths,
                vec![(settings.clone(), PathKind::Regular)]
            );
            let plan = adapter
                .plan(&context(&fixture, &options, &env), &detection, caps)
                .unwrap();
            assert!(!plan.render_only, "{settings_file}");
            assert_eq!(activations(&plan).len(), 1, "{settings_file}");
            let patched = patch_agent_setting(
                original,
                *format,
                &["theme".to_string()],
                Some(&json!("kiseki")),
                None,
            )
            .unwrap();
            assert!(patched.contains("kiseki"), "{patched}");
            assert!(patched.contains("tuiMode"), "{patched}");
        }
    }

    #[test]
    fn blocked_hosts_degrade_to_render_only_without_writing_the_settings_file() {
        let env = EnvContext::local();
        for (override_key, settings_file, _, adapter) in &AGENTS {
            let fixture = fixture(adapter, override_key);
            let options = opt_in(adapter);
            let settings = fixture.root.join(settings_file);
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            let caps = adapter.capabilities(&detection, &env);

            // SSH: host writes are suppressed for the whole plan.
            let ssh = EnvContext {
                is_ssh: true,
                ..env.clone()
            };
            let ssh_plan = adapter
                .plan(&context(&fixture, &options, &ssh), &detection, caps)
                .unwrap();
            assert!(ssh_plan.render_only, "{settings_file}");
            assert!(activations(&ssh_plan).is_empty(), "{settings_file}");
            assert_eq!(ssh_plan.host_writes().count(), 0, "{settings_file}");

            // Global artifacts-only mode suppresses host writes the same way.
            let render_only = PlanOptions {
                render_only: true,
                ..opt_in(adapter)
            };
            let plan = adapter
                .plan(&context(&fixture, &render_only, &env), &detection, caps)
                .unwrap();
            assert!(plan.render_only, "{settings_file}");
            assert!(activations(&plan).is_empty(), "{settings_file}");
            assert_eq!(plan.host_writes().count(), 0, "{settings_file}");

            // A settings path we may not write: the drop-in stays planned, the
            // activation degrades with a diagnostic naming file and key.
            let readonly = DetectionReport {
                extra_config_paths: vec![(settings.clone(), PathKind::ReadOnlyFile)],
                ..detection.clone()
            };
            let plan = adapter
                .plan(&context(&fixture, &options, &env), &readonly, caps)
                .unwrap();
            assert!(plan.render_only, "{settings_file}");
            assert!(activations(&plan).is_empty(), "{settings_file}");
            assert!(plan.has_generated(adapter.artifact), "{settings_file}");
            let diagnostic = skipped_diagnostic(&plan, adapter);
            assert_eq!(diagnostic.severity, DiagnosticSeverity::Info);
            assert!(
                diagnostic.message.contains(settings_file),
                "{}",
                diagnostic.message
            );
            assert!(
                diagnostic.message.contains("theme"),
                "{}",
                diagnostic.message
            );
        }
    }

    #[test]
    fn unhook_removes_only_the_activation_value_it_wrote() {
        let env = EnvContext::local();
        for (override_key, settings_file, format, adapter) in &AGENTS {
            let fixture = fixture(adapter, override_key);
            let settings = fixture.root.join(settings_file);
            let key = ["theme".to_string()];

            // No settings file: unhook must never create one.
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            let unhook = adapter
                .plan_unhook(&detection, fixture.platform.paths())
                .unwrap();
            assert!(activations(&unhook).is_empty(), "{settings_file}");
            assert!(
                matches!(
                    unhook.operations.as_slice(),
                    [FileOperation::RemoveHostFile { .. }]
                ),
                "{settings_file}"
            );

            // Our own value is removed, unrelated keys survive.
            std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
            let original = match format {
                AgentSettingsFormat::Toml => "tuiMode = \"dark\"\ntheme = \"kiseki\"\n",
                AgentSettingsFormat::Json => {
                    "{\n  \"tuiMode\": \"dark\",\n  \"theme\": \"kiseki\"\n}\n"
                }
            };
            std::fs::write(&settings, original).unwrap();
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            let unhook = adapter
                .plan_unhook(&detection, fixture.platform.paths())
                .unwrap();
            assert_eq!(
                activations(&unhook),
                vec![Activation {
                    target: settings.clone(),
                    format: *format,
                    path: key.to_vec(),
                    value: None,
                    expect: Some(json!("kiseki")),
                }],
                "{settings_file}"
            );
            let patched =
                patch_agent_setting(original, *format, &key, None, Some(&json!("kiseki"))).unwrap();
            assert!(!patched.contains("kiseki"), "{patched}");
            assert!(patched.contains("tuiMode"), "{patched}");

            // A theme the user picked afterwards is left alone.
            let other = match format {
                AgentSettingsFormat::Toml => "theme = \"dark\"\n",
                AgentSettingsFormat::Json => "{\n  \"theme\": \"dark\"\n}\n",
            };
            std::fs::write(&settings, other).unwrap();
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            let unhook = adapter
                .plan_unhook(&detection, fixture.platform.paths())
                .unwrap();
            assert_eq!(activations(&unhook).len(), 1, "{settings_file}");
            assert_eq!(
                patch_agent_setting(other, *format, &key, None, Some(&json!("kiseki"))).unwrap(),
                other
            );
        }
    }

    #[test]
    fn malformed_settings_degrade_to_render_only_with_a_diagnostic() {
        let env = EnvContext::local();

        let kimi = NativeThemeAdapter::KIMI;
        let kimi_fixture = fixture(&kimi, "KIMI_CODE_HOME");
        let options = opt_in(&kimi);
        let settings = kimi_fixture.root.join("tui.toml");
        for original in [
            // A multi-line array would be mangled by the line-based rewrite.
            "theme = [\n  \"dark\",\n]\n",
            // Already invalid TOML.
            "theme = \"unterminated\n",
            // A dotted key would collide with the root key we insert.
            "theme.name = \"dark\"\n",
        ] {
            std::fs::write(&settings, original).unwrap();
            let detection = kimi.detect(&env, &kimi_fixture.platform).unwrap();
            let caps = kimi.capabilities(&detection, &env);
            let plan = kimi
                .plan(&context(&kimi_fixture, &options, &env), &detection, caps)
                .unwrap();
            assert!(plan.render_only, "{original}");
            assert!(activations(&plan).is_empty(), "{original}");
            assert!(plan.has_generated(artifact_names::AGENTS_KIMI_JSON));
            let diagnostic = skipped_diagnostic(&plan, &kimi);
            assert_eq!(diagnostic.severity, DiagnosticSeverity::Info);
            assert!(
                diagnostic.message.contains("tui.toml"),
                "{}",
                diagnostic.message
            );
            assert!(
                diagnostic.message.contains("theme = \"kiseki\""),
                "{}",
                diagnostic.message
            );
        }

        // Invalid JSON degrades the same way, with the JSON spelling of the key.
        let minimax = NativeThemeAdapter::MINIMAX_CODE;
        let minimax_fixture = fixture(&minimax, "MINIMAX_DATA_DIR");
        let options = opt_in(&minimax);
        let settings = minimax_fixture.root.join("tui/tui-settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, "{\n  \"theme\": \n}\n").unwrap();
        let detection = minimax.detect(&env, &minimax_fixture.platform).unwrap();
        let caps = minimax.capabilities(&detection, &env);
        let plan = minimax
            .plan(&context(&minimax_fixture, &options, &env), &detection, caps)
            .unwrap();
        assert!(plan.render_only);
        assert!(activations(&plan).is_empty());
        let diagnostic = skipped_diagnostic(&plan, &minimax);
        assert_eq!(diagnostic.severity, DiagnosticSeverity::Info);
        assert!(
            diagnostic.message.contains("tui-settings.json"),
            "{}",
            diagnostic.message
        );
        assert!(
            diagnostic.message.contains("\"theme\": \"kiseki\""),
            "{}",
            diagnostic.message
        );
    }
}
