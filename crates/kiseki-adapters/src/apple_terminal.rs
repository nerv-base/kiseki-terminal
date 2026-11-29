//! Update the existing default settings set only inside macOS Terminal or on explicit request.

use std::path::{Path, PathBuf};

use kiseki_compiler::{apple_terminal::lint, artifact_names::APPLE_TERMINAL_VISUAL};
use kiseki_platform::{PathKind, Platform, ReloadOutcome};
use kiseki_types::{CapabilityFlags, EnvContext, OsKind, Result};

use crate::{
    Adapter, AdapterKind, AdapterPlan, DetectionReport, FileOperation, IntegrationTier,
    PlanContext, ValidationReport,
};

pub struct AppleTerminalAdapter;

impl Adapter for AppleTerminalAdapter {
    fn id(&self) -> &'static str {
        "apple-terminal"
    }
    fn display_name(&self) -> &'static str {
        "Apple Terminal"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Terminal
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier1Managed
    }

    fn detect(&self, env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        if platform.os() != OsKind::MacOs {
            return Ok(DetectionReport::not_installed(
                "Apple Terminal is macOS-only",
            ));
        }
        let active = env.terminal_is("apple-terminal");
        let installed =
            active || platform.exists(Path::new("/System/Applications/Utilities/Terminal.app"));
        let target = platform
            .env_var("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|home| home.join("Library/Preferences/com.apple.Terminal.plist"));
        Ok(DetectionReport {
            installed,
            version: None,
            path_kind: target
                .as_deref()
                .map(|p| platform.inspect(p))
                .unwrap_or(PathKind::Missing),
            config_path: target,
            extra_config_paths: Vec::new(),
            active_in_session: active,
            notes: Vec::new(),
        })
    }

    fn capabilities(&self, _: &DetectionReport, _: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::PALETTE_16 | CapabilityFlags::FONT_SINGLE_ONLY
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if !detection.active_in_session && !ctx.options.explicit_only {
            return Ok(plan);
        }
        if !plan.add_generated(ctx.artifacts, APPLE_TERMINAL_VISUAL) {
            return Ok(plan);
        }
        plan.render_only = !ctx.options.host_writes_allowed(ctx.env) || detection.is_read_only();
        if !plan.render_only {
            if let (Some(target), Some(visual)) = (
                &detection.config_path,
                ctx.artifacts.get(APPLE_TERMINAL_VISUAL),
            ) {
                plan.push(FileOperation::AppleTerminalProfile {
                    target: target.clone(),
                    visual: Some(visual.to_owned()),
                });
            }
        }
        Ok(plan)
    }

    fn validate(&self, plan: &AdapterPlan, _: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (_, content) in plan.generated_writes() {
            for diagnostic in lint(content) {
                report.push(diagnostic);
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
        Ok(ReloadOutcome::Skipped {
            detail: "Terminal reads the profile when it reloads its preferences / Terminal 重新载入偏好时读取配色".into(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if let Some(target) = &detection.config_path {
            plan.push(FileOperation::AppleTerminalProfile {
                target: target.clone(),
                visual: None,
            });
        }
        Ok(plan)
    }
}
