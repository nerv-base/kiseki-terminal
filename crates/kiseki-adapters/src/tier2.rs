//! Tier 2 ecosystem opt-in adapters (RFC-0003 §4).
//!
//! All ten Tier 2 artefacts are always compiled into `<kiseki_config>/generated/`
//! so dotfiles / Nix users can reference them immediately. Host drops (e.g.
//! `themes/kiseki.*`, `colors/kiseki.*`, or `tmux.conf` anchor) only happen
//! when the user explicitly opts in via `--only <id>` or `enabledAdapters` in
//! `config.toml`, guaranteeing zero unsolicited edits to complex editor/tool configs.

pub(crate) mod native_agents;

use std::path::PathBuf;

use kiseki_compiler::artifact_names;
use kiseki_compiler::marker::{MARKER_BEGIN, MARKER_END};
use kiseki_platform::{PathKind, Platform, ReloadOutcome};
use kiseki_types::{CapabilityFlags, Diagnostic, EnvContext, Multiplexer, OsKind, Result};

use crate::{
    render_only_diagnostic, Adapter, AdapterKind, AdapterPlan, DetectionReport, FileOperation,
    IntegrationTier, PlanContext, ValidationReport,
};

fn home_dir(platform: &dyn Platform) -> Option<PathBuf> {
    platform.home_dir()
}

fn xdg_config_home(platform: &dyn Platform) -> Option<PathBuf> {
    if let Some(xdg) = platform
        .env_var("XDG_CONFIG_HOME")
        .filter(|v| !v.trim().is_empty())
    {
        return Some(PathBuf::from(xdg));
    }
    home_dir(platform).map(|h| h.join(".config"))
}

fn appdata_or_xdg(platform: &dyn Platform) -> Option<PathBuf> {
    if platform.os() == OsKind::Windows {
        platform
            .env_var("APPDATA")
            .map(PathBuf::from)
            .or_else(|| xdg_config_home(platform))
    } else {
        xdg_config_home(platform)
    }
}

fn plan_drop_in_theme(
    id: &'static str,
    artifact_rel: &'static str,
    ctx: &PlanContext<'_>,
    detection: &DetectionReport,
    usage_hint: &str,
) -> AdapterPlan {
    plan_drop_in_theme_gated(
        id,
        artifact_rel,
        ctx,
        detection,
        usage_hint,
        ctx.options.explicit_only,
    )
}

fn plan_agent_drop_in_theme(
    id: &'static str,
    artifact_rel: &'static str,
    ctx: &PlanContext<'_>,
    detection: &DetectionReport,
    usage_hint: &str,
) -> AdapterPlan {
    plan_drop_in_theme_gated(
        id,
        artifact_rel,
        ctx,
        detection,
        usage_hint,
        ctx.options.allows_agent_host_write(id),
    )
}

fn plan_drop_in_theme_gated(
    id: &'static str,
    artifact_rel: &'static str,
    ctx: &PlanContext<'_>,
    detection: &DetectionReport,
    usage_hint: &str,
    opted_in: bool,
) -> AdapterPlan {
    let mut plan = AdapterPlan::new(id);
    if !opted_in {
        // Generated file is still emitted via `generated_baseline`; keep plan
        // empty so default auto runs never mutate opt-in host directories.
        return plan;
    }
    plan.add_generated(ctx.artifacts, artifact_rel);
    let Some(content) = ctx.artifacts.get(artifact_rel) else {
        return plan;
    };
    let Some(target) = detection.config_path.as_ref() else {
        return plan;
    };
    if !ctx.options.host_writes_allowed(ctx.env) {
        plan.render_only = true;
        plan.diagnostic(
            Diagnostic::info(
                format!("adapter.{id}.render-only"),
                format!("host writes suppressed; copy generated/{artifact_rel} manually"),
            )
            .with_hint(usage_hint.to_string()),
        );
        return plan;
    }
    if !detection.path_kind.is_writable() {
        plan.render_only = true;
        plan.diagnostic(render_only_diagnostic(
            id,
            target,
            detection.path_kind.label(),
            usage_hint.to_string(),
        ));
        return plan;
    }
    plan.push(FileOperation::WriteHostFile {
        target: target.clone(),
        content: content.to_string(),
    });
    plan
}

fn plan_drop_in_unhook(id: &'static str, detection: &DetectionReport) -> AdapterPlan {
    let mut plan = AdapterPlan::new(id);
    if let Some(target) = detection.config_path.as_ref() {
        plan.push(FileOperation::RemoveHostFile {
            target: target.clone(),
        });
    }
    plan
}

// ---------------------------------------------------------------------------
// Neovim
// ---------------------------------------------------------------------------

pub struct NeovimAdapter;

impl NeovimAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_NVIM_COLORS_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        let base = if platform.os() == OsKind::Windows {
            platform
                .env_var("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| xdg_config_home(platform))?
        } else {
            xdg_config_home(platform)?
        };
        Some(base.join("nvim").join("colors").join("kiseki.lua"))
    }
}

impl Adapter for NeovimAdapter {
    fn id(&self) -> &'static str {
        "neovim"
    }
    fn display_name(&self) -> &'static str {
        "Neovim"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Editor
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("nvim").is_some() || path_kind != PathKind::Missing;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: platform.env_var("NVIM").is_some(),
            notes: vec![
                "opt-in Tier 2: use `--only neovim` then `:colorscheme kiseki`".to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::PALETTE_16
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::NVIM_LUA,
            ctx,
            detection,
            "add `vim.cmd.colorscheme('kiseki')` or `dofile('.../generated/nvim/kiseki.lua')` to init.lua",
        ))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "run `:colorscheme kiseki` in Neovim to pick up the updated palette"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Vim
// ---------------------------------------------------------------------------

pub struct VimAdapter;

impl VimAdapter {
    fn override_path(platform: &dyn Platform) -> Option<PathBuf> {
        platform
            .env_var("KISEKI_VIM_COLORS_FILE")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        Self::override_path(platform).or_else(|| {
            let runtime = if platform.os() == OsKind::Windows {
                "vimfiles"
            } else {
                ".vim"
            };
            Some(home_dir(platform)?.join(runtime).join("colors/kiseki.vim"))
        })
    }

    /// Current and pre-upgrade Windows destinations eligible for journal-verified uninstall.
    pub fn windows_uninstall_paths(platform: &dyn Platform) -> Vec<PathBuf> {
        if let Some(explicit) = Self::override_path(platform) {
            return vec![explicit];
        }
        let Some(home) = home_dir(platform) else {
            return Vec::new();
        };
        vec![
            home.join("vimfiles/colors/kiseki.vim"),
            home.join(".vim/colors/kiseki.vim"),
        ]
    }
}

impl Adapter for VimAdapter {
    fn id(&self) -> &'static str {
        "vim"
    }
    fn display_name(&self) -> &'static str {
        "Vim"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Editor
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("vim").is_some() || path_kind != PathKind::Missing;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["opt-in Tier 2: use `--only vim` then `:colorscheme kiseki`".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::PALETTE_16
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::VIM_VIM,
            ctx,
            detection,
            "add `colorscheme kiseki` to ~/.vimrc",
        ))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "run `:colorscheme kiseki` in Vim".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Helix
// ---------------------------------------------------------------------------

pub struct HelixAdapter;

impl HelixAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_HELIX_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            appdata_or_xdg(platform)?
                .join("helix")
                .join("themes")
                .join("kiseki.toml"),
        )
    }
}

impl Adapter for HelixAdapter {
    fn id(&self) -> &'static str {
        "helix"
    }
    fn display_name(&self) -> &'static str {
        "Helix"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Editor
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("hx").is_some()
            || platform.which("helix").is_some()
            || path_kind != PathKind::Missing;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["opt-in Tier 2: set `theme = \"kiseki\"` in helix/config.toml".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, env: &EnvContext) -> CapabilityFlags {
        let mut flags = CapabilityFlags::TRUECOLOR | CapabilityFlags::PALETTE_16;
        if !env.is_ssh && env.os != OsKind::Windows {
            flags |= CapabilityFlags::HOT_RELOAD_SIGNAL;
        }
        flags
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::HELIX_TOML,
            ctx,
            detection,
            "set `theme = \"kiseki\"` in ~/.config/helix/config.toml",
        ))
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::HELIX_TOML && toml::from_str::<toml::Value>(content).is_err()
            {
                report.push(Diagnostic::error(
                    "adapter.helix.invalid-toml",
                    "generated helix/kiseki.toml is not valid TOML",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        caps: CapabilityFlags,
        platform: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        if !caps.contains(CapabilityFlags::HOT_RELOAD_SIGNAL) {
            return Ok(ReloadOutcome::AutoReload {
                detail: "Helix theme updated; run `:config-reload` inside Helix".to_string(),
            });
        }
        let args: &[&str] = if platform.os() == OsKind::MacOs {
            &["-USR1", "-a", "-x", "hx"]
        } else {
            &["-USR1", "-x", "hx"]
        };
        match platform.run("pkill", args) {
            Ok(out) if out.success() => Ok(ReloadOutcome::Signalled {
                detail: "sent SIGUSR1 to hx".to_string(),
            }),
            _ => Ok(ReloadOutcome::NotRunning {
                detail: "no running Helix (hx) instance found".to_string(),
            }),
        }
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// tmux
// ---------------------------------------------------------------------------

pub struct TmuxAdapter;

impl TmuxAdapter {
    fn config_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_TMUX_CONF")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        if platform.os() == OsKind::Windows {
            return None;
        }
        let home = home_dir(platform)?;
        let xdg = xdg_config_home(platform)?.join("tmux").join("tmux.conf");
        let dot = home.join(".tmux.conf");
        if platform.exists(&dot) {
            Some(dot)
        } else if platform.exists(&xdg) {
            Some(xdg)
        } else {
            Some(dot)
        }
    }
}

impl Adapter for TmuxAdapter {
    fn id(&self) -> &'static str {
        "tmux"
    }
    fn display_name(&self) -> &'static str {
        "tmux"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Multiplexer
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        if platform.os() == OsKind::Windows {
            return Ok(DetectionReport::not_installed("tmux targets Unix/WSL"));
        }
        let config_path = Self::config_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("tmux").is_some()
            || path_kind != PathKind::Missing
            || env.multiplexer == Some(Multiplexer::Tmux);
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: env.multiplexer == Some(Multiplexer::Tmux),
            notes: vec![
                "opt-in Tier 2: use `--only tmux` to mount source-file in tmux.conf".to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, env: &EnvContext) -> CapabilityFlags {
        let mut flags = CapabilityFlags::TRUECOLOR
            | CapabilityFlags::PALETTE_16
            | CapabilityFlags::SUPPORTS_INCLUDE;
        if !env.is_ssh && env.os != OsKind::Windows {
            flags |= CapabilityFlags::HOT_RELOAD_SIGNAL;
        }
        flags
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if !ctx.options.explicit_only {
            return Ok(plan);
        }
        plan.add_generated(ctx.artifacts, artifact_names::TMUX_CONF);
        let gen_path = ctx.paths.generated(artifact_names::TMUX_CONF);
        let Some(target) = detection.config_path.as_ref() else {
            return Ok(plan);
        };
        if !ctx.options.host_writes_allowed(ctx.env) {
            plan.render_only = true;
            plan.diagnostic(
                Diagnostic::info("adapter.tmux.render-only", "host writes suppressed")
                    .with_hint(format!("source-file \"{}\"", gen_path.display())),
            );
            return Ok(plan);
        }
        if !detection.path_kind.is_writable() {
            plan.render_only = true;
            plan.diagnostic(render_only_diagnostic(
                self.id(),
                target,
                detection.path_kind.label(),
                format!("source-file \"{}\"", gen_path.display()),
            ));
            return Ok(plan);
        }
        plan.push(FileOperation::UpsertMarkerBlock {
            target: target.clone(),
            begin: MARKER_BEGIN.to_string(),
            end: MARKER_END.to_string(),
            body: format!("source-file \"{}\"", gen_path.display()),
        });
        Ok(plan)
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        caps: CapabilityFlags,
        platform: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        if !caps.contains(CapabilityFlags::HOT_RELOAD_SIGNAL) || platform.which("tmux").is_none() {
            return Ok(ReloadOutcome::NotRunning {
                detail: "tmux reload skipped".to_string(),
            });
        }
        let gen = platform.paths().generated(artifact_names::TMUX_CONF);
        match platform.run("tmux", &["source-file", &gen.to_string_lossy()]) {
            Ok(out) if out.success() => Ok(ReloadOutcome::Signalled {
                detail: "reloaded tmux via `tmux source-file`".to_string(),
            }),
            _ => Ok(ReloadOutcome::NotRunning {
                detail: "no active tmux server found".to_string(),
            }),
        }
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if let Some(target) = detection.config_path.as_ref() {
            plan.push(FileOperation::RemoveMarkerBlock {
                target: target.clone(),
                begin: MARKER_BEGIN.to_string(),
                end: MARKER_END.to_string(),
            });
        }
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Zellij
// ---------------------------------------------------------------------------

pub struct ZellijAdapter;

impl ZellijAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_ZELLIJ_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            xdg_config_home(platform)?
                .join("zellij")
                .join("themes")
                .join("kiseki.kdl"),
        )
    }
}

impl Adapter for ZellijAdapter {
    fn id(&self) -> &'static str {
        "zellij"
    }
    fn display_name(&self) -> &'static str {
        "Zellij"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::Multiplexer
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("zellij").is_some()
            || path_kind != PathKind::Missing
            || env.multiplexer == Some(Multiplexer::Zellij);
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: env.multiplexer == Some(Multiplexer::Zellij),
            notes: vec!["opt-in Tier 2: set `theme \"kiseki\"` in zellij/config.kdl".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::PALETTE_16
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::ZELLIJ_KDL,
            ctx,
            detection,
            "set `theme \"kiseki\"` in ~/.config/zellij/config.kdl",
        ))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Zellij theme file updated".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// OpenCode
// ---------------------------------------------------------------------------

pub struct OpenCodeAdapter;

impl OpenCodeAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_OPENCODE_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            xdg_config_home(platform)?
                .join("opencode")
                .join("themes")
                .join("kiseki.json"),
        )
    }
}

impl Adapter for OpenCodeAdapter {
    fn id(&self) -> &'static str {
        "opencode"
    }
    fn display_name(&self) -> &'static str {
        "OpenCode"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let config_dir_exists = config_path
            .as_deref()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .is_some_and(|dir| platform.exists(dir));
        let installed = platform.which("opencode").is_some()
            || path_kind != PathKind::Missing
            || config_dir_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["Coding Agent TUI: select `kiseki` theme in OpenCode (supports transparent background)".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let artifact_rel = if ctx.artifacts.contains(artifact_names::AGENTS_OPENCODE_JSON) {
            artifact_names::AGENTS_OPENCODE_JSON
        } else {
            artifact_names::OPENCODE_JSON
        };
        Ok(plan_agent_drop_in_theme(
            self.id(),
            artifact_rel,
            ctx,
            detection,
            "select `kiseki` theme inside OpenCode",
        ))
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if (path == artifact_names::OPENCODE_JSON
                || path == artifact_names::AGENTS_OPENCODE_JSON)
                && serde_json::from_str::<serde_json::Value>(content).is_err()
            {
                report.push(Diagnostic::error(
                    "adapter.opencode.invalid-json",
                    "generated opencode.json is not valid JSON",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "OpenCode theme JSON updated; pick `kiseki` in OpenCode settings if not active"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Claude Code (RFC-0007 §7 — native ~/.claude/themes/kiseki.json hot-reload)
// ---------------------------------------------------------------------------

pub struct ClaudeCodeAdapter;

impl ClaudeCodeAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_CLAUDE_CODE_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            home_dir(platform)?
                .join(".claude")
                .join("themes")
                .join("kiseki.json"),
        )
    }
}

impl Adapter for ClaudeCodeAdapter {
    fn id(&self) -> &'static str {
        "claude-code"
    }
    fn display_name(&self) -> &'static str {
        "Claude Code"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let dot_claude_exists =
            home_dir(platform).is_some_and(|h| platform.exists(&h.join(".claude")));
        let installed = platform.which("claude").is_some()
            || path_kind != PathKind::Missing
            || dot_claude_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: platform.env_var("CLAUDECODE").is_some(),
            notes: vec!["Coding Agent TUI: run `/theme` in Claude Code and pick `Kiseki` (native hot-reload)".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::PALETTE_16 | CapabilityFlags::HOT_RELOAD_WATCH
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CLAUDE_CODE_JSON,
            ctx,
            detection,
            "run `/theme` in Claude Code and select `Kiseki`",
        ))
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::AGENTS_CLAUDE_CODE_JSON
                && serde_json::from_str::<serde_json::Value>(content).is_err()
            {
                report.push(Diagnostic::error(
                    "adapter.claude-code.invalid-json",
                    "generated agents/claude-code.json is not valid JSON",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Claude Code hot-reloads ~/.claude/themes/kiseki.json; run `/theme` to select `Kiseki` if not active".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Codex CLI (RFC-0007 §7 — native ~/.codex/themes/kiseki.tmTheme)
// ---------------------------------------------------------------------------

pub struct CodexAdapter;

impl CodexAdapter {
    fn codex_home(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("CODEX_HOME")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(home_dir(platform)?.join(".codex"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_CODEX_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            Self::codex_home(platform)?
                .join("themes")
                .join("kiseki.tmTheme"),
        )
    }
}

impl Adapter for CodexAdapter {
    fn id(&self) -> &'static str {
        "codex"
    }
    fn display_name(&self) -> &'static str {
        "Codex CLI"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let codex_dir_exists = Self::codex_home(platform).is_some_and(|dir| platform.exists(&dir));
        let installed =
            platform.which("codex").is_some() || path_kind != PathKind::Missing || codex_dir_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec![
                "Coding Agent TUI: run `/theme` in Codex CLI and pick `kiseki` (TextMate .tmTheme)"
                    .to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CODEX_TMTHEME,
            ctx,
            detection,
            "run `/theme` in Codex CLI and select `kiseki` (or set `[tui] theme = \"kiseki\"` in ~/.codex/config.toml)",
        ))
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::AGENTS_CODEX_TMTHEME
                && (!content.starts_with("<?xml") || !content.contains("<plist"))
            {
                report.push(Diagnostic::error(
                    "adapter.codex.invalid-tmtheme",
                    "generated agents/codex.tmTheme is not a valid TextMate XML plist",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Codex CLI .tmTheme updated; run `/theme` and select `kiseki` if not active"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Pi Coding Agent (RFC-0007 §7 — native ~/.pi/agent/themes/kiseki.json)
// ---------------------------------------------------------------------------

pub struct PiAdapter;

impl PiAdapter {
    fn pi_dir(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("PI_CODING_AGENT_DIR")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(home_dir(platform)?.join(".pi").join("agent"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_PI_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(Self::pi_dir(platform)?.join("themes").join("kiseki.json"))
    }

    fn hud_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_PI_HUD_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        if platform
            .env_var("KISEKI_PI_THEME_FILE")
            .is_some_and(|v| !v.trim().is_empty())
        {
            return None;
        }
        Some(
            Self::pi_dir(platform)?
                .join("extensions")
                .join("kiseki-hud.ts"),
        )
    }
}

impl Adapter for PiAdapter {
    fn id(&self) -> &'static str {
        "pi"
    }
    fn display_name(&self) -> &'static str {
        "Pi Coding Agent"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let extra_config_paths = Self::hud_path(platform)
            .map(|hud| {
                let kind = platform.inspect(&hud);
                vec![(hud, kind)]
            })
            .unwrap_or_default();
        let dir_exists = Self::pi_dir(platform).is_some_and(|dir| platform.exists(&dir));
        let installed =
            platform.which("pi").is_some() || path_kind != PathKind::Missing || dir_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths,
            active_in_session: false,
            notes: vec!["Coding Agent TUI: select `kiseki` in Pi `/settings` → Theme (or `pi --use-theme kiseki`, native hot-reload & \"\" transparency)".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::HOT_RELOAD_WATCH
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_PI_JSON,
            ctx,
            detection,
            "open `/settings` → Theme in Pi Coding Agent and select `kiseki` (or launch `pi --use-theme kiseki`)",
        );
        if ctx.options.allows_agent_host_write(self.id()) {
            plan.add_generated(ctx.artifacts, artifact_names::AGENTS_PI_HUD_JSON);
            plan.add_generated(ctx.artifacts, artifact_names::AGENTS_PI_HUD_TS);
            if ctx.options.host_writes_allowed(ctx.env) {
                if let Some((hud_target, hud_kind)) = detection.extra_config_paths.first() {
                    if ctx.options.agent_hud {
                        if hud_kind.is_writable() {
                            if let Some(content) =
                                ctx.artifacts.get(artifact_names::AGENTS_PI_HUD_TS)
                            {
                                plan.push(FileOperation::WriteHostFile {
                                    target: hud_target.clone(),
                                    content: content.to_string(),
                                });
                            }
                        }
                    } else if *hud_kind != PathKind::Missing && hud_kind.is_writable() {
                        plan.push(FileOperation::RemoveHostFile {
                            target: hud_target.clone(),
                        });
                    }
                }
            }
        }
        Ok(plan)
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::AGENTS_PI_JSON
                && serde_json::from_str::<serde_json::Value>(content).is_err()
            {
                report.push(Diagnostic::error(
                    "adapter.pi.invalid-json",
                    "generated agents/pi.json is not valid JSON",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Pi Coding Agent hot-reloads ~/.pi/agent/themes/kiseki.json".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        for (extra, kind) in &detection.extra_config_paths {
            if *kind != PathKind::Missing {
                plan.push(FileOperation::RemoveHostFile {
                    target: extra.clone(),
                });
            }
        }
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Gemini CLI (RFC-0007 §7 — lossless CST JSON patch on ~/.gemini/settings.json)
// ---------------------------------------------------------------------------

pub struct GeminiCliAdapter;

impl GeminiCliAdapter {
    fn gemini_dir(platform: &dyn Platform) -> Option<PathBuf> {
        Some(home_dir(platform)?.join(".gemini"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_GEMINI_CLI_SETTINGS")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(Self::gemini_dir(platform)?.join("settings.json"))
    }
}

fn json_to_cst(value: &serde_json::Value) -> jsonc_parser::cst::CstInputValue {
    use jsonc_parser::cst::CstInputValue;
    match value {
        serde_json::Value::Null => CstInputValue::Null,
        serde_json::Value::Bool(b) => CstInputValue::Bool(*b),
        serde_json::Value::Number(n) => CstInputValue::Number(n.to_string()),
        serde_json::Value::String(s) => CstInputValue::String(s.clone()),
        serde_json::Value::Array(items) => {
            CstInputValue::Array(items.iter().map(json_to_cst).collect())
        }
        serde_json::Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), json_to_cst(v)))
                .collect(),
        ),
    }
}

/// Losslessly patches `ui.customThemes.Kiseki` and `ui.theme = "Kiseki"` in
/// Gemini CLI's `settings.json`, preserving comments and all other user keys.
pub fn patch_gemini_cli_settings(original: &str, theme_json: &str) -> Result<String> {
    let theme_val: serde_json::Value = serde_json::from_str(theme_json).map_err(|e| {
        kiseki_types::KisekiError::adapter("gemini-cli", format!("invalid theme JSON: {e}"))
    })?;
    let source = if original.trim().is_empty() {
        "{}\n"
    } else {
        original
    };
    let root =
        jsonc_parser::cst::CstRootNode::parse(source, &jsonc_parser::ParseOptions::default())
            .map_err(|e| {
                kiseki_types::KisekiError::adapter("gemini-cli", format!("settings.json: {e}"))
            })?;
    let obj = if let Some(obj) = root.object_value() {
        obj
    } else if root.value().is_some() {
        return Err(kiseki_types::KisekiError::adapter(
            "gemini-cli",
            "settings.json root must be a JSON object",
        ));
    } else {
        root.object_value_or_set()
    };

    let ui = match obj.get("ui") {
        Some(prop) => prop.object_value().ok_or_else(|| {
            kiseki_types::KisekiError::adapter(
                "gemini-cli",
                "`ui` in settings.json is not an object; refusing to overwrite user data",
            )
        })?,
        None => obj.object_value_or_set("ui"),
    };
    let custom_themes = match ui.get("customThemes") {
        Some(prop) => prop.object_value().ok_or_else(|| {
            kiseki_types::KisekiError::adapter(
                "gemini-cli",
                "`ui.customThemes` is not an object; refusing to overwrite user data",
            )
        })?,
        None => ui.object_value_or_set("customThemes"),
    };
    if let Some(prop) = custom_themes.get("Kiseki") {
        prop.set_value(json_to_cst(&theme_val));
    } else {
        custom_themes.append("Kiseki", json_to_cst(&theme_val));
    }
    if let Some(prop) = ui.get("theme") {
        prop.set_value(jsonc_parser::cst::CstInputValue::String(
            "Kiseki".to_string(),
        ));
    } else {
        ui.append(
            "theme",
            jsonc_parser::cst::CstInputValue::String("Kiseki".to_string()),
        );
    }

    let mut out = root.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Losslessly removes `ui.customThemes.Kiseki` (and clears `ui.theme` only if it
/// points to `"Kiseki"`) from Gemini CLI's `settings.json`.
pub fn unhook_gemini_cli_settings(original: &str) -> Result<String> {
    if original.trim().is_empty() {
        return Ok(original.to_string());
    }
    let root =
        jsonc_parser::cst::CstRootNode::parse(original, &jsonc_parser::ParseOptions::default())
            .map_err(|e| {
                kiseki_types::KisekiError::adapter("gemini-cli", format!("settings.json: {e}"))
            })?;
    let Some(obj) = root.object_value() else {
        return Ok(original.to_string());
    };
    if let Some(ui) = obj.get("ui").and_then(|p| p.object_value()) {
        if let Some(custom) = ui.get("customThemes").and_then(|p| p.object_value()) {
            if let Some(kiseki) = custom.get("Kiseki") {
                kiseki.remove();
            }
            if custom.children_exclude_trivia_and_tokens().is_empty() {
                if let Some(prop) = ui.get("customThemes") {
                    prop.remove();
                }
            }
        }
        if let Some(theme_prop) = ui.get("theme") {
            let is_kiseki = theme_prop
                .value()
                .and_then(|v| v.to_serde_value())
                .and_then(|v| v.as_str().map(str::to_string))
                .is_some_and(|s| s == "Kiseki");
            if is_kiseki {
                theme_prop.remove();
            }
        }
        if ui.children_exclude_trivia_and_tokens().is_empty() {
            if let Some(prop) = obj.get("ui") {
                prop.remove();
            }
        }
    }
    Ok(root.to_string())
}

impl Adapter for GeminiCliAdapter {
    fn id(&self) -> &'static str {
        "gemini-cli"
    }
    fn display_name(&self) -> &'static str {
        "Gemini CLI"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let dir_exists = Self::gemini_dir(platform).is_some_and(|dir| platform.exists(&dir));
        let installed =
            platform.which("gemini").is_some() || path_kind != PathKind::Missing || dir_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["Coding Agent TUI: lossless JSON patch of ui.customThemes.Kiseki in ~/.gemini/settings.json".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR | CapabilityFlags::REQUIRES_JSONC_PATCH
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if !ctx.options.allows_agent_host_write(self.id()) {
            return Ok(plan);
        }
        plan.add_generated(ctx.artifacts, artifact_names::AGENTS_GEMINI_CLI_JSON);
        let Some(theme_json) = ctx.artifacts.get(artifact_names::AGENTS_GEMINI_CLI_JSON) else {
            return Ok(plan);
        };
        let Some(target) = detection.config_path.as_ref() else {
            return Ok(plan);
        };
        if !ctx.options.host_writes_allowed(ctx.env) {
            plan.render_only = true;
            plan.diagnostic(
                Diagnostic::info(
                    "adapter.gemini-cli.render-only",
                    "host writes suppressed; copy generated/agents/gemini-cli.json into ~/.gemini/settings.json#ui.customThemes.Kiseki",
                ),
            );
            return Ok(plan);
        }
        if !detection.path_kind.is_writable() {
            plan.render_only = true;
            plan.diagnostic(render_only_diagnostic(
                self.id(),
                target,
                detection.path_kind.label(),
                "copy generated/agents/gemini-cli.json into ~/.gemini/settings.json#ui.customThemes.Kiseki".to_string(),
            ));
            return Ok(plan);
        }
        plan.push(FileOperation::PatchGeminiCliSettings {
            target: target.clone(),
            theme_json: theme_json.to_string(),
        });
        Ok(plan)
    }

    fn validate(&self, plan: &AdapterPlan, platform: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for op in &plan.operations {
            if let FileOperation::PatchGeminiCliSettings { target, theme_json } = op {
                let existing = platform.read_to_string(target)?.unwrap_or_default();
                if let Err(err) = patch_gemini_cli_settings(&existing, theme_json) {
                    report.push(Diagnostic::error(
                        "adapter.gemini-cli.invalid-settings",
                        err.to_string(),
                    ));
                }
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Gemini CLI settings.json updated (`ui.customThemes.Kiseki`); restart Gemini CLI or run `/theme`".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if let Some(target) = detection.config_path.as_ref() {
            if detection.path_kind != PathKind::Missing {
                plan.push(FileOperation::UnhookGeminiCliSettings {
                    target: target.clone(),
                });
            }
        }
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Charm Crush (RFC-0007 §7 — native $XDG_CONFIG_HOME/crush/themes/kiseki.json)
// ---------------------------------------------------------------------------

pub struct CrushAdapter;

impl CrushAdapter {
    fn crush_dir(platform: &dyn Platform) -> Option<PathBuf> {
        Some(xdg_config_home(platform)?.join("crush"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_CRUSH_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            Self::crush_dir(platform)?
                .join("themes")
                .join("kiseki.json"),
        )
    }
}

impl Adapter for CrushAdapter {
    fn id(&self) -> &'static str {
        "crush"
    }
    fn display_name(&self) -> &'static str {
        "Charm Crush"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let dir_exists = Self::crush_dir(platform).is_some_and(|dir| platform.exists(&dir));
        let installed =
            platform.which("crush").is_some() || path_kind != PathKind::Missing || dir_exists;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec![
                "Coding Agent TUI: drop-in theme at ~/.config/crush/themes/kiseki.json".to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CRUSH_JSON,
            ctx,
            detection,
            "select `kiseki` in Charm Crush theme settings",
        ))
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::AGENTS_CRUSH_JSON
                && serde_json::from_str::<serde_json::Value>(content).is_err()
            {
                report.push(Diagnostic::error(
                    "adapter.crush.invalid-json",
                    "generated agents/crush.json is not valid JSON",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Charm Crush theme file updated (~/.config/crush/themes/kiseki.json)"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// Antigravity CLI (`agy`) (RFC-0007 §4.2 & §7 — Tier 3 ANSI passthrough)
// ---------------------------------------------------------------------------

pub struct AgyAdapter;

impl AgyAdapter {
    pub fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_AGY_SETTINGS")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            home_dir(platform)?
                .join(".gemini")
                .join("antigravity-cli")
                .join("settings.json"),
        )
    }
}

impl Adapter for AgyAdapter {
    fn id(&self) -> &'static str {
        "agy"
    }
    fn display_name(&self) -> &'static str {
        "Antigravity CLI (agy)"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::AgentTui
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier3AnsiPassthrough
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::settings_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("agy").is_some() || path_kind != PathKind::Missing;
        let mut notes = Vec::new();
        if installed {
            let mut color_scheme_is_terminal = false;
            if let Some(path) = config_path.as_deref() {
                if let Ok(Some(raw)) = platform.read_to_string(path) {
                    if let Ok(val) = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
                        &raw,
                        &jsonc_parser::ParseOptions::default(),
                    ) {
                        color_scheme_is_terminal = val
                            .get("colorScheme")
                            .and_then(|v| v.as_str())
                            .is_some_and(|s| s == "terminal");
                    }
                }
            }
            if color_scheme_is_terminal {
                notes.push("colorScheme is set to `terminal` — inherits Kiseki palette, wallpaper & shaders automatically".to_string());
            } else {
                notes.push("set `\"colorScheme\": \"terminal\"` in ~/.gemini/antigravity-cli/settings.json (or enable `kiseki agent profile on`) so agy inherits Kiseki's palette & shaders".to_string());
            }
        } else {
            notes.push("ANSI passthrough: inherits terminal palette & shaders when `colorScheme` is `terminal`".to_string());
        }
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes,
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::PALETTE_16 | CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        _ctx: &PlanContext<'_>,
        _d: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        // Tier 3 ANSI passthrough: never edits agy settings.json directly.
        Ok(AdapterPlan::new(self.id()))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "Antigravity CLI (agy) inherits terminal palette automatically when `colorScheme` is `terminal`".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        _d: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(AdapterPlan::new(self.id()))
    }
}

pub(crate) struct PaletteAgentAdapter {
    id: &'static str,
    name: &'static str,
    commands: &'static [&'static str],
    hint: &'static str,
}

impl PaletteAgentAdapter {
    pub const QODER: Self = Self {
        id: "qoder",
        name: "Qoder CLI",
        commands: &["qoder", "qodercli"],
        hint: "Select ANSI in /theme to use the terminal palette",
    };
    pub const QWEN: Self = Self {
        id: "qwen-code",
        name: "Qwen Code",
        commands: &["qwen"],
        hint: Self::QODER.hint,
    };
    pub const COPILOT: Self = Self {
        id: "copilot",
        name: "GitHub Copilot CLI",
        commands: &["copilot"],
        hint: "Use /theme default; fixed-color elements follow Copilot's own theme",
    };
    pub const ZCODE: Self = Self {
        id: "zcode",
        name: "ZCode",
        commands: &["zcode"],
        hint:
            "ZCode inherits the terminal palette for ANSI colors; its own UI controls fixed colors",
    };
}

impl Adapter for PaletteAgentAdapter {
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
        IntegrationTier::Tier3AnsiPassthrough
    }
    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        Ok(DetectionReport {
            installed: self
                .commands
                .iter()
                .any(|cmd| platform.which(cmd).is_some()),
            ..DetectionReport::not_installed(self.hint)
        })
    }
    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::PALETTE_16
    }
    fn plan(
        &self,
        _: &PlanContext<'_>,
        _: &DetectionReport,
        _: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(AdapterPlan::new(self.id))
    }
    fn validate(&self, _: &AdapterPlan, _: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }
    fn reload(
        &self,
        _: &DetectionReport,
        _: CapabilityFlags,
        _: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::Skipped {
            detail: self.hint.into(),
        })
    }
    fn plan_unhook(
        &self,
        _: &DetectionReport,
        _: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(AdapterPlan::new(self.id))
    }
}

// ---------------------------------------------------------------------------
// bat
// ---------------------------------------------------------------------------

pub struct BatAdapter;

impl BatAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_BAT_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        if let Some(bat_cfg) = platform
            .env_var("BAT_CONFIG_DIR")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(bat_cfg).join("themes").join("Kiseki.tmTheme"));
        }
        Some(
            appdata_or_xdg(platform)?
                .join("bat")
                .join("themes")
                .join("Kiseki.tmTheme"),
        )
    }
}

impl Adapter for BatAdapter {
    fn id(&self) -> &'static str {
        "bat"
    }
    fn display_name(&self) -> &'static str {
        "bat"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::DevTool
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = kiseki_platform::deps::executable(platform, "bat").is_some()
            || platform.which("batcat").is_some()
            || path_kind != PathKind::Missing;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["opt-in Tier 2: use `--only bat` then export BAT_THEME=Kiseki".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::BAT_TMTHEME,
            ctx,
            detection,
            "run `bat cache --build` and set `BAT_THEME=Kiseki`",
        ))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        platform: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        let bin = if platform.which("bat").is_some() {
            Some("bat".to_string())
        } else if platform.which("batcat").is_some() {
            Some("batcat".to_string())
        } else {
            kiseki_platform::deps::executable(platform, "bat")
                .map(|path| path.to_string_lossy().into_owned())
        };
        let Some(bin) = bin else {
            return Ok(ReloadOutcome::Skipped {
                detail: "bat binary not found; run `bat cache --build` after installing bat"
                    .to_string(),
            });
        };
        match platform.run(&bin, &["cache", "--build"]) {
            Ok(out) if out.success() => Ok(ReloadOutcome::Signalled {
                detail: format!("rebuilt bat theme cache (`{bin} cache --build`)"),
            }),
            Ok(out) => Ok(ReloadOutcome::Failed {
                detail: format!(
                    "{bin} cache --build exited with {}: {}",
                    out.status,
                    out.stderr.trim()
                ),
            }),
            Err(err) => Ok(ReloadOutcome::Failed {
                detail: err.to_string(),
            }),
        }
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

// ---------------------------------------------------------------------------
// delta (pure generated artefact, never edits ~/.gitconfig)
// ---------------------------------------------------------------------------

pub struct DeltaAdapter;

impl Adapter for DeltaAdapter {
    fn id(&self) -> &'static str {
        "delta"
    }
    fn display_name(&self) -> &'static str {
        "git-delta"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::DevTool
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        Ok(DetectionReport {
            installed: platform.which("delta").is_some(),
            version: None,
            config_path: None,
            path_kind: PathKind::Missing,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec![
                "opt-in Tier 2: include generated/delta.gitconfig from ~/.gitconfig".to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        _d: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if !ctx.options.explicit_only {
            return Ok(plan);
        }
        plan.add_generated(ctx.artifacts, artifact_names::DELTA_GITCONFIG);
        plan.diagnostic(
            Diagnostic::info(
                "adapter.delta.include",
                "generated/delta.gitconfig updated; add [include] to ~/.gitconfig to activate",
            )
            .with_hint(format!(
                "[include]\n  path = {}\n[delta]\n  features = kiseki",
                ctx.paths
                    .generated(artifact_names::DELTA_GITCONFIG)
                    .display()
            )),
        );
        Ok(plan)
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "git-delta reads generated/delta.gitconfig on next git diff".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        _d: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(AdapterPlan::new(self.id()))
    }
}

// ---------------------------------------------------------------------------
// lazygit (pure generated artefact, never edits user's lazygit config.yml)
// ---------------------------------------------------------------------------

pub struct LazygitAdapter;

impl Adapter for LazygitAdapter {
    fn id(&self) -> &'static str {
        "lazygit"
    }
    fn display_name(&self) -> &'static str {
        "lazygit"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::DevTool
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        Ok(DetectionReport {
            installed: platform.which("lazygit").is_some(),
            version: None,
            config_path: None,
            path_kind: PathKind::Missing,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec![
                "opt-in Tier 2: append generated/lazygit.yml to LG_CONFIG_FILE".to_string(),
            ],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        _d: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        if !ctx.options.explicit_only {
            return Ok(plan);
        }
        plan.add_generated(ctx.artifacts, artifact_names::LAZYGIT_YML);
        let generated = ctx.paths.generated(artifact_names::LAZYGIT_YML);
        let path = generated.to_string_lossy();
        let hint = if ctx.env.os == OsKind::Windows {
            format!("$env:LG_CONFIG_FILE = $(if ($env:LG_CONFIG_FILE) {{ $env:LG_CONFIG_FILE }} else {{ Join-Path (lazygit --print-config-dir) 'config.yml' }}) + ',' + '{}'", path.replace('\'', "''"))
        } else {
            format!("export LG_CONFIG_FILE=\"${{LG_CONFIG_FILE:-$(lazygit --print-config-dir)/config.yml}},\"'{}'", path.replace('\'', "'\\''"))
        };
        plan.diagnostic(
            Diagnostic::info(
                "adapter.lazygit.include",
                "generated/lazygit.yml updated; include via LG_CONFIG_FILE",
            )
            .with_hint(hint),
        );
        Ok(plan)
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "lazygit reads generated/lazygit.yml on next launch".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        _d: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(AdapterPlan::new(self.id()))
    }
}

// ---------------------------------------------------------------------------
// btop
// ---------------------------------------------------------------------------

pub struct BtopAdapter;

impl BtopAdapter {
    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_BTOP_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            xdg_config_home(platform)?
                .join("btop")
                .join("themes")
                .join("kiseki.theme"),
        )
    }
}

impl Adapter for BtopAdapter {
    fn id(&self) -> &'static str {
        "btop"
    }
    fn display_name(&self) -> &'static str {
        "btop"
    }
    fn kind(&self) -> AdapterKind {
        AdapterKind::SystemMonitor
    }
    fn tier(&self) -> IntegrationTier {
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let config_path = Self::target_path(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = platform.which("btop").is_some() || path_kind != PathKind::Missing;
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths: Vec::new(),
            active_in_session: false,
            notes: vec!["opt-in Tier 2: select `kiseki` theme in btop options".to_string()],
        })
    }

    fn capabilities(&self, _d: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        CapabilityFlags::TRUECOLOR
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _c: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_theme(
            self.id(),
            artifact_names::BTOP_THEME,
            ctx,
            detection,
            "set `color_theme = \"kiseki\"` in ~/.config/btop/btop.conf",
        ))
    }

    fn validate(&self, _p: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        Ok(ValidationReport::ok())
    }

    fn reload(
        &self,
        _d: &DetectionReport,
        _c: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        Ok(ReloadOutcome::AutoReload {
            detail: "btop theme updated".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        Ok(plan_drop_in_unhook(self.id(), detection))
    }
}

#[cfg(test)]
mod agent_tests {
    use super::*;
    use crate::PlanOptions;
    use kiseki_compiler::{compile, CompileInput, CompileOptions};
    use kiseki_platform::MockPlatform;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::RenderingProfile;

    fn resolved_theme() -> ResolvedTheme {
        let pack = ThemePack {
            manifest: serde_json::from_str(include_str!("../../../themes/nerv-eva/manifest.json"))
                .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        };
        ResolvedTheme::from_pack(&pack, RenderingProfile::Static)
    }

    #[test]
    fn vim_uses_the_native_runtime_directory_on_each_platform() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        for (os, runtime) in [(OsKind::Windows, "vimfiles"), (OsKind::MacOs, ".vim")] {
            platform.set_os(os);
            let detection = VimAdapter.detect(&EnvContext::local(), &platform).unwrap();
            assert_eq!(
                detection.config_path,
                Some(dir.path().join(runtime).join("colors/kiseki.vim"))
            );
        }
    }

    #[test]
    fn lazygit_hint_uses_the_hosts_shell_and_config_directory() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let options = PlanOptions {
            explicit_only: true,
            ..PlanOptions::default()
        };
        for (os, assignment) in [
            (OsKind::Windows, "$env:LG_CONFIG_FILE"),
            (OsKind::MacOs, "export LG_CONFIG_FILE"),
        ] {
            platform.set_os(os);
            let env = EnvContext {
                os,
                ..EnvContext::local()
            };
            let ctx = PlanContext {
                theme: &theme,
                artifacts: &output.artifacts,
                env: &env,
                paths: platform.paths(),
                options: &options,
            };
            let detection = LazygitAdapter.detect(&env, &platform).unwrap();
            let plan = LazygitAdapter
                .plan(
                    &ctx,
                    &detection,
                    LazygitAdapter.capabilities(&detection, &env),
                )
                .unwrap();
            let hint = plan.diagnostics.items[0].hint.as_deref().unwrap();
            assert!(
                hint.contains(assignment) && hint.contains("lazygit --print-config-dir"),
                "{os}: {hint}"
            );
        }
    }

    #[test]
    fn palette_agent_detection_accepts_each_launcher_without_owning_host_files() {
        let env = EnvContext::default();
        for adapter in [
            PaletteAgentAdapter::QODER,
            PaletteAgentAdapter::QWEN,
            PaletteAgentAdapter::COPILOT,
            PaletteAgentAdapter::ZCODE,
        ] {
            for command in adapter.commands {
                let dir = tempfile::tempdir().unwrap();
                let platform = MockPlatform::new(dir.path());
                assert!(!adapter.detect(&env, &platform).unwrap().installed);
                platform.set_env(&format!("KISEKI_WHICH_{command}"), command);
                let report = adapter.detect(&env, &platform).unwrap();
                assert!(report.installed);
                assert!(report.all_config_paths().is_empty());
                assert!(adapter
                    .plan_unhook(&report, platform.paths())
                    .unwrap()
                    .operations
                    .is_empty());
            }
        }
    }

    #[test]
    fn native_agent_directories_and_commands_follow_host_conventions() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let env = EnvContext::local();
        let registry = crate::AdapterRegistry::standard();
        for os in [OsKind::MacOs, OsKind::Linux, OsKind::Windows] {
            for (id, relative, command) in [
                ("kimi", ".kimi-code/themes/kiseki.json", "kimi"),
                ("minimax-code", ".minimax/tui/themes/kiseki.json", "mcode"),
                ("stepcode", ".stepcode/agent/themes/kiseki.json", "step"),
            ] {
                let host = MockPlatform::new(dir.path());
                host.set_os(os);
                let home_key = if os == OsKind::Windows {
                    "USERPROFILE"
                } else {
                    "HOME"
                };
                host.set_env(home_key, dir.path().to_str().unwrap());
                let adapter = registry.by_id(id).unwrap();
                let report = adapter.detect(&env, &host).unwrap();
                assert_eq!(adapter.kind(), AdapterKind::AgentTui);
                assert_eq!(adapter.tier(), IntegrationTier::Tier2OptInArtifact);
                assert_eq!(report.config_path.unwrap(), dir.path().join(relative));
                assert!(!report.installed);
                let launcher = if command == "step" {
                    dir.path().join(".stepcode/bin/step")
                } else {
                    dir.path().join("bin").join(command)
                };
                host.set_env(
                    &format!("KISEKI_WHICH_{command}"),
                    launcher.to_str().unwrap(),
                );
                assert!(adapter.detect(&env, &host).unwrap().installed);
            }
        }
        let adapter = registry.by_id("minimax-code").unwrap();
        for (var, root) in [
            ("MAVIS_DATA_DIR", "legacy"),
            ("MINIMAX_DATA_DIR", "primary"),
        ] {
            let root = dir.path().join(root);
            platform.set_env(var, root.to_str().unwrap());
            assert_eq!(
                adapter
                    .detect(&env, &platform)
                    .unwrap()
                    .config_path
                    .unwrap(),
                root.join("tui/themes/kiseki.json"),
            );
        }
        platform.set_env("STEP_CODING_AGENT_DIR", "~/custom-agent");
        assert_eq!(
            registry
                .by_id("stepcode")
                .unwrap()
                .detect(&env, &platform)
                .unwrap()
                .config_path
                .unwrap(),
            dir.path().join("custom-agent/themes/kiseki.json")
        );
    }

    #[test]
    fn stepcode_distinguishes_the_step_launcher_from_smallstep_without_running_it() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let adapter = native_agents::NativeThemeAdapter::STEPCODE;
        let detected = || {
            adapter
                .detect(&EnvContext::local(), &platform)
                .unwrap()
                .installed
        };
        let other_step = dir.path().join("smallstep/bin/step");
        platform.set_env("KISEKI_WHICH_step", other_step.to_str().unwrap());
        assert!(!detected());
        let step = dir.path().join(".stepcode/bin/step");
        platform.set_env("KISEKI_WHICH_step", step.to_str().unwrap());
        assert!(detected());
        platform.set_env("KISEKI_WHICH_step", other_step.to_str().unwrap());
        let standalone = dir.path().join("custom-install");
        std::fs::create_dir_all(&standalone).unwrap();
        std::fs::write(standalone.join("step.exe"), []).unwrap();
        platform.set_os(OsKind::Windows);
        platform.set_env("STEP_INSTALL_DIR", standalone.to_str().unwrap());
        assert!(detected());
        assert!(platform.commands().is_empty());
    }

    #[test]
    fn new_agent_targets_install_only_their_native_themes_on_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let registry = crate::AdapterRegistry::standard();
        let env = EnvContext::local();
        let defaults = PlanOptions::default();
        let default_ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            options: &defaults,
            env: &env,
            paths: platform.paths(),
        };
        for (id, override_dir, file, artifact, watches) in [
            (
                "kimi",
                "KIMI_CODE_HOME",
                "themes/kiseki.json",
                artifact_names::AGENTS_KIMI_JSON,
                false,
            ),
            (
                "minimax-code",
                "MINIMAX_DATA_DIR",
                "tui/themes/kiseki.json",
                artifact_names::AGENTS_MINIMAX_CODE_JSON,
                true,
            ),
            (
                "stepcode",
                "STEP_CODING_AGENT_DIR",
                "themes/kiseki.json",
                artifact_names::AGENTS_STEPCODE_JSON,
                true,
            ),
        ] {
            let root = dir.path().join(id);
            std::fs::create_dir_all(&root).unwrap();
            platform.set_env(override_dir, root.to_str().unwrap());
            let adapter = registry.by_id(id).unwrap();
            let detection = adapter.detect(&env, &platform).unwrap();
            let target = root.join(file);
            assert!(detection.installed);
            assert_eq!(detection.config_path.as_ref(), Some(&target));
            let caps = adapter.capabilities(&detection, &env);
            assert!(caps.contains(CapabilityFlags::TRUECOLOR));
            assert_eq!(caps.supports_hot_reload(), watches);
            assert_eq!(
                matches!(
                    adapter.reload(&detection, caps, &platform).unwrap(),
                    ReloadOutcome::AutoReload { .. }
                ),
                watches
            );
            assert!(adapter
                .plan(&default_ctx, &detection, caps)
                .unwrap()
                .operations
                .is_empty());
            let options = PlanOptions {
                agent_targets: vec![id.to_string()],
                ..PlanOptions::default()
            };
            let ctx = PlanContext {
                options: &options,
                ..default_ctx
            };
            let plan = adapter.plan(&ctx, &detection, caps).unwrap();
            assert!(plan.has_generated(artifact));
            assert!(!adapter.validate(&plan, &platform).unwrap().has_fatal());
            assert!(matches!(plan.host_writes().collect::<Vec<_>>().as_slice(),
                [FileOperation::WriteHostFile { target: path, content }]
                    if path == &target && Some(content.as_str()) == output.artifacts.get(artifact)
            ));
            let unhook = adapter.plan_unhook(&detection, platform.paths()).unwrap();
            assert!(
                matches!(unhook.operations.as_slice(), [FileOperation::RemoveHostFile { target: path }] if path == &target)
            );
            let ssh = EnvContext {
                is_ssh: true,
                ..env.clone()
            };
            let ssh_ctx = PlanContext { env: &ssh, ..ctx };
            let ssh_plan = adapter.plan(&ssh_ctx, &detection, caps).unwrap();
            assert!(ssh_plan.render_only && ssh_plan.has_generated(artifact));
            assert_eq!(ssh_plan.host_writes().count(), 0);
            let readonly = DetectionReport {
                path_kind: PathKind::ReadOnlyFile,
                ..detection
            };
            let readonly_plan = adapter.plan(&ctx, &readonly, caps).unwrap();
            assert!(readonly_plan.render_only && readonly_plan.has_generated(artifact));
            assert_eq!(readonly_plan.host_writes().count(), 0);
        }
        let zcode = registry.by_id("zcode").unwrap();
        let detection = zcode.detect(&env, &platform).unwrap();
        let caps = zcode.capabilities(&detection, &env);
        assert_eq!(zcode.tier(), IntegrationTier::Tier3AnsiPassthrough);
        assert_eq!(caps, CapabilityFlags::PALETTE_16);
        let opts = PlanOptions {
            explicit_only: true,
            only: vec!["zcode".to_string()],
            ..PlanOptions::default()
        };
        let ctx = PlanContext {
            options: &opts,
            ..default_ctx
        };
        assert!(zcode
            .plan(&ctx, &detection, caps)
            .unwrap()
            .operations
            .is_empty());
    }

    #[test]
    fn coding_agent_adapters_require_opt_in_and_unhook_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let oc_path = dir.path().join("opencode/themes/kiseki.json");
        let cc_path = dir.path().join("claude/themes/kiseki.json");
        let cx_path = dir.path().join("codex/themes/kiseki.tmTheme");
        platform.set_env("KISEKI_OPENCODE_THEME_FILE", oc_path.to_str().unwrap());
        platform.set_env("KISEKI_CLAUDE_CODE_THEME_FILE", cc_path.to_str().unwrap());
        platform.set_env("KISEKI_CODEX_THEME_FILE", cx_path.to_str().unwrap());

        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let env = EnvContext::default();

        let adapters: Vec<(&dyn Adapter, &std::path::Path)> = vec![
            (&OpenCodeAdapter, oc_path.as_path()),
            (&ClaudeCodeAdapter, cc_path.as_path()),
            (&CodexAdapter, cx_path.as_path()),
        ];

        // 1. Without opt-in (`explicit_only = false`, `agent_targets = []`), plans are empty.
        let default_opts = PlanOptions::default();
        let default_ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            env: &env,
            paths: platform.paths(),
            options: &default_opts,
        };
        for (adapter, _) in &adapters {
            let det = adapter.detect(&env, &platform).unwrap();
            let caps = adapter.capabilities(&det, &env);
            let plan = adapter.plan(&default_ctx, &det, caps).unwrap();
            assert!(
                plan.operations.is_empty(),
                "{} must not write host files without opt-in",
                adapter.id()
            );
        }

        // 2. With `agent_targets` configured, each adapter writes its drop-in file.
        let opted_opts = PlanOptions {
            agent_targets: vec![
                "opencode".to_string(),
                "claude-code".to_string(),
                "codex".to_string(),
            ],
            ..PlanOptions::default()
        };
        let opted_ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            env: &env,
            paths: platform.paths(),
            options: &opted_opts,
        };
        for (adapter, expected_target) in &adapters {
            let det = adapter.detect(&env, &platform).unwrap();
            let caps = adapter.capabilities(&det, &env);
            let plan = adapter.plan(&opted_ctx, &det, caps).unwrap();
            assert!(
                plan.operations.iter().any(|op| matches!(
                    op,
                    FileOperation::WriteHostFile { target, .. } if target == expected_target
                )),
                "{} must write to {}",
                adapter.id(),
                expected_target.display()
            );

            // Create the file and verify `plan_unhook` removes it.
            std::fs::create_dir_all(expected_target.parent().unwrap()).unwrap();
            std::fs::write(expected_target, b"test").unwrap();
            let det_existing = adapter.detect(&env, &platform).unwrap();
            let unhook = adapter
                .plan_unhook(&det_existing, platform.paths())
                .unwrap();
            assert!(
                unhook.operations.iter().any(|op| matches!(
                    op,
                    FileOperation::RemoveHostFile { target } if target == expected_target
                )),
                "{} unhook must remove {}",
                adapter.id(),
                expected_target.display()
            );
        }
    }

    #[test]
    fn gemini_cli_patch_and_unhook_preserve_comments_and_user_keys() {
        let original = "{\n  // keep me\n  \"selectedAuthType\": \"oauth-personal\",\n  \"ui\": {\n    \"customThemes\": {\n      \"UserTheme\": { \"name\": \"UserTheme\" }\n    }\n  }\n}\n";
        let theme = r#"{"name":"Kiseki","type":"custom","Background":"none"}"#;
        let patched = patch_gemini_cli_settings(original, theme).unwrap();
        assert!(patched.contains("// keep me"));
        assert!(patched.contains("\"selectedAuthType\""));
        assert!(patched.contains("\"UserTheme\""));
        assert!(patched.contains("\"Kiseki\""));
        assert!(patched.contains("\"theme\": \"Kiseki\""));

        let restored = unhook_gemini_cli_settings(&patched).unwrap();
        assert!(restored.contains("// keep me"));
        assert!(restored.contains("\"selectedAuthType\""));
        assert!(restored.contains("\"UserTheme\""));
        assert!(!restored.contains("\"Kiseki\""));
    }

    #[test]
    fn pi_adapter_deploys_and_removes_optional_hud_extension() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let pi_dir = dir.path().join("pi-agent");
        platform.set_env("PI_CODING_AGENT_DIR", &pi_dir.to_string_lossy());
        let env = EnvContext::default();

        let pack = ThemePack {
            manifest: serde_json::from_str(include_str!(
                "../../../themes/starlight-8bit/manifest.json"
            ))
            .unwrap(),
            tokens: serde_json::from_str(include_str!(
                "../../../themes/starlight-8bit/tokens.json"
            ))
            .unwrap(),
        };
        let theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Static);
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();

        let adapter = PiAdapter;
        let expected_theme = pi_dir.join("themes").join("kiseki.json");
        let expected_hud = pi_dir.join("extensions").join("kiseki-hud.ts");

        // 1. agent_hud = true deploys both theme and extension
        let opts_on = PlanOptions {
            agent_targets: vec!["pi".to_string()],
            agent_hud: true,
            ..PlanOptions::default()
        };
        let ctx_on = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            env: &env,
            paths: platform.paths(),
            options: &opts_on,
        };
        let det = adapter.detect(&env, &platform).unwrap();
        let caps = adapter.capabilities(&det, &env);
        let plan_on = adapter.plan(&ctx_on, &det, caps).unwrap();
        assert!(plan_on.operations.iter().any(|op| matches!(
            op,
            FileOperation::WriteHostFile { target, .. } if target == &expected_theme
        )));
        assert!(plan_on.operations.iter().any(|op| matches!(
            op,
            FileOperation::WriteHostFile { target, .. } if target == &expected_hud
        )));

        // 2. agent_hud = false removes existing extension while keeping theme
        std::fs::create_dir_all(expected_hud.parent().unwrap()).unwrap();
        std::fs::write(&expected_hud, b"// hud").unwrap();
        let det_existing = adapter.detect(&env, &platform).unwrap();
        let opts_off = PlanOptions {
            agent_targets: vec!["pi".to_string()],
            agent_hud: false,
            ..PlanOptions::default()
        };
        let ctx_off = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            env: &env,
            paths: platform.paths(),
            options: &opts_off,
        };
        let plan_off = adapter.plan(&ctx_off, &det_existing, caps).unwrap();
        assert!(plan_off.operations.iter().any(|op| matches!(
            op,
            FileOperation::RemoveHostFile { target } if target == &expected_hud
        )));

        // 3. plan_unhook removes both theme and HUD extension
        std::fs::create_dir_all(expected_theme.parent().unwrap()).unwrap();
        std::fs::write(&expected_theme, b"{}").unwrap();
        let det_both = adapter.detect(&env, &platform).unwrap();
        let unhook = adapter.plan_unhook(&det_both, platform.paths()).unwrap();
        assert!(unhook.operations.iter().any(|op| matches!(
            op,
            FileOperation::RemoveHostFile { target } if target == &expected_theme
        )));
        assert!(unhook.operations.iter().any(|op| matches!(
            op,
            FileOperation::RemoveHostFile { target } if target == &expected_hud
        )));
    }
}
