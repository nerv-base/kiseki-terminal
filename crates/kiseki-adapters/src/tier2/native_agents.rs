use std::path::{Path, PathBuf};

use kiseki_compiler::artifact_names;
use kiseki_platform::{KisekiPaths, Platform, ReloadOutcome};
use kiseki_types::{CapabilityFlags, Diagnostic, EnvContext, OsKind, Result};

use super::{plan_agent_drop_in_theme, plan_drop_in_unhook};
use crate::{
    Adapter, AdapterKind, AdapterPlan, DetectionReport, IntegrationTier, PlanContext,
    ValidationReport,
};

pub(crate) struct NativeThemeAdapter {
    id: &'static str,
    name: &'static str,
    command: &'static str,
    root: fn(&dyn Platform) -> Option<PathBuf>,
    theme_file: &'static str,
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
        artifact: artifact_names::AGENTS_STEPCODE_JSON,
        watches_theme: true,
        hint: "Select `kiseki` in `/settings` under Theme, or launch `step --use-theme kiseki`; StepCode watches the active theme",
    };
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
        let installed = root.is_some_and(|dir| platform.exists(&dir))
            || launcher_installed(platform, self.command);
        let mut report = DetectionReport::not_installed(self.hint);
        if let Some(path) = &config_path {
            report.path_kind = platform.inspect(path);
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
        Ok(plan_agent_drop_in_theme(
            self.id,
            self.artifact,
            ctx,
            detection,
            self.hint,
        ))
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
        Ok(plan_drop_in_unhook(self.id, detection))
    }
}
