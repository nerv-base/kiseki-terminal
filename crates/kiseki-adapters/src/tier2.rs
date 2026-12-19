//! Tier 2 ecosystem opt-in adapters (RFC-0003 §4).
//!
//! All ten Tier 2 artefacts are always compiled into `<kiseki_config>/generated/`
//! so dotfiles / Nix users can reference them immediately. Host drops (e.g.
//! `themes/kiseki.*`, `colors/kiseki.*`, or `tmux.conf` anchor) only happen
//! when the user explicitly opts in via `--only <id>` or `enabledAdapters` in
//! `config.toml`, guaranteeing zero unsolicited edits to complex editor/tool configs.

pub(crate) mod native_agents;

use std::path::{Path, PathBuf};

use kiseki_compiler::artifact_names;
use kiseki_compiler::marker::{MARKER_BEGIN, MARKER_END};
use kiseki_platform::{PathKind, Platform, ReloadOutcome};
use kiseki_types::{CapabilityFlags, Diagnostic, EnvContext, Multiplexer, OsKind, Result};

use crate::agent_settings::{patch_agent_setting, AgentSettingsFormat};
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
// Agent host settings (theme activation keys + transparency switches)
// ---------------------------------------------------------------------------
//
// A drop-in theme file is inert until the host is told to use it, so every
// Coding Agent adapter also writes the host's own theme-setting key. Hosts that
// paint their own opaque chrome additionally need a transparency switch, which
// is only emitted when the compiled theme's agent surface is transparent.
//
// `plan()` receives no `platform` handle, so it cannot read the settings file to
// learn whether the patch would succeed — and a patch error at apply time fails
// the whole transaction (see `kiseki-tx`). `detect()` therefore probes the file
// once and hands the verdict to `plan()` through a marker note, so a settings
// file Kiseki must not rewrite degrades the plan to `render_only` instead of
// erroring out.

/// Prefix of the `DetectionReport::notes` entry that records a settings file
/// whose current shape must not be rewritten automatically.
const UNPATCHABLE_SETTINGS_PREFIX: &str = "kiseki:settings-unpatchable:";

/// Prefix of the `DetectionReport::notes` entry that records a settings file
/// whose current shape must not be *cleaned up* automatically either.
const UNREMOVABLE_SETTINGS_PREFIX: &str = "kiseki:settings-unremovable:";

fn unpatchable_settings_marker(settings: &Path) -> String {
    format!("{UNPATCHABLE_SETTINGS_PREFIX}{}", settings.display())
}

fn unremovable_settings_marker(settings: &Path) -> String {
    format!("{UNREMOVABLE_SETTINGS_PREFIX}{}", settings.display())
}

fn settings_are_unpatchable(detection: &DetectionReport, settings: &Path) -> bool {
    let marker = unpatchable_settings_marker(settings);
    detection.notes.iter().any(|note| note.starts_with(&marker))
}

fn settings_are_unremovable(detection: &DetectionReport, settings: &Path) -> bool {
    let marker = unremovable_settings_marker(settings);
    detection.notes.iter().any(|note| note.starts_with(&marker))
}

fn settings_text_parses(
    format: AgentSettingsFormat,
    text: &str,
) -> std::result::Result<(), String> {
    match format {
        AgentSettingsFormat::Toml => toml::from_str::<toml::Table>(text)
            .map(|_| ())
            .map_err(|err| format!("patched TOML would not parse: {err}")),
        AgentSettingsFormat::Json => jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            text,
            &jsonc_parser::ParseOptions::default(),
        )
        .map(|_| ())
        .map_err(|err| format!("patched JSON would not parse: {err}")),
    }
}

fn read_settings_text(
    platform: &dyn Platform,
    settings: &Path,
) -> std::result::Result<String, String> {
    match platform.read_to_string(settings) {
        Ok(Some(text)) => Ok(text),
        // A missing file is patched from an empty document.
        Ok(None) => Ok(String::new()),
        Err(err) => Err(format!("cannot read {}: {err}", settings.display())),
    }
}

/// Runs the *write* patch the plan would apply against the settings file as it
/// exists right now and reports whether emitting it is safe.
///
/// `Ok(())` means the transaction will rewrite the file into a document that
/// still parses. `Err(reason)` means `plan()` must degrade to `render_only`.
fn probe_agent_setting(
    platform: &dyn Platform,
    settings: &Path,
    format: AgentSettingsFormat,
    path: &[&str],
) -> std::result::Result<(), String> {
    let original = read_settings_text(platform, settings)?;
    let key: Vec<String> = path.iter().map(|segment| segment.to_string()).collect();
    // The probe value only exercises the *shape* of the document: either the
    // patch refuses (root/parent is not an object, table header is quoted or
    // dotted) or it produces text that no longer parses (inline table, array,
    // multi-line value). The real value is written by the transaction itself.
    let probe = serde_json::Value::String("kiseki-probe".to_string());
    let updated = patch_agent_setting(&original, format, &key, Some(&probe), None)
        .map_err(|err| err.to_string())?;
    settings_text_parses(format, &updated)
}

/// Same dry run for the *removal* patch `plan_unhook()` would apply, so a
/// settings file Kiseki cannot parse never fails the unhook transaction.
fn probe_agent_setting_removal(
    platform: &dyn Platform,
    settings: &Path,
    format: AgentSettingsFormat,
    path: &[&str],
    expect: Option<&serde_json::Value>,
) -> std::result::Result<(), String> {
    let original = read_settings_text(platform, settings)?;
    let key: Vec<String> = path.iter().map(|segment| segment.to_string()).collect();
    let updated = patch_agent_setting(&original, format, &key, None, expect)
        .map_err(|err| err.to_string())?;
    settings_text_parses(format, &updated)
}

/// Records unpatchable / unremovable marker notes for `settings` when any of
/// the `keys` the adapter writes (or later removes) cannot be applied safely.
///
/// `keys` pairs each key path with the `expect` value `plan_unhook()` guards the
/// removal with.
fn note_unpatchable_agent_settings(
    platform: &dyn Platform,
    notes: &mut Vec<String>,
    settings: &Path,
    format: AgentSettingsFormat,
    keys: &[(&[&str], Option<serde_json::Value>)],
) {
    for (key, expect) in keys {
        if let Err(reason) = probe_agent_setting(platform, settings, format, key) {
            notes.push(format!(
                "{} — `{}` cannot be written automatically ({reason}); set it by hand",
                unpatchable_settings_marker(settings),
                key.join(".")
            ));
        }
        if let Err(reason) =
            probe_agent_setting_removal(platform, settings, format, key, expect.as_ref())
        {
            notes.push(format!(
                "{} — `{}` cannot be removed automatically ({reason}); remove it by hand",
                unremovable_settings_marker(settings),
                key.join(".")
            ));
        }
    }
}

/// Inspects a host settings file, probes every key the adapter writes, and
/// returns the `extra_config_paths` entry for it.
fn agent_settings_entry(
    platform: &dyn Platform,
    notes: &mut Vec<String>,
    settings: Option<PathBuf>,
    format: AgentSettingsFormat,
    keys: &[(&[&str], Option<serde_json::Value>)],
) -> Option<(PathBuf, PathKind)> {
    let path = settings?;
    let kind = platform.inspect(&path);
    note_unpatchable_agent_settings(platform, notes, &path, format, keys);
    Some((path, kind))
}

/// The host settings file is always recorded as the *last* `extra_config_paths`
/// entry (Pi's HUD drop-in keeps the first slot), so `plan()` can find it
/// without a `platform` handle and without matching an overridable file name.
fn agent_settings_path(detection: &DetectionReport) -> Option<&(PathBuf, PathKind)> {
    detection.extra_config_paths.last()
}

/// `config_path` as an `extra_config_paths`-shaped entry, for the adapters whose
/// settings file *is* the detected config path (Gemini CLI, Qoder, Qwen Code).
fn config_path_entry(detection: &DetectionReport) -> Option<(PathBuf, PathKind)> {
    detection
        .config_path
        .as_ref()
        .map(|path| (path.clone(), detection.path_kind.clone()))
}

/// Human instruction for a settings key Kiseki could not write itself.
fn manual_setting_hint(
    format: AgentSettingsFormat,
    path: &[&str],
    value: &serde_json::Value,
    target: &Path,
) -> String {
    let key = path.join(".");
    match format {
        AgentSettingsFormat::Toml if path.len() == 2 => format!(
            "set `[{}] {} = {}` in {}",
            path[0],
            path[1],
            value,
            target.display()
        ),
        AgentSettingsFormat::Toml => {
            format!("set `{key} = {value}` in {}", target.display())
        }
        AgentSettingsFormat::Json => {
            format!("set `{key}` to `{value}` in {}", target.display())
        }
    }
}

/// Pushes one gated `PatchAgentSetting` write.
///
/// Gated exactly like the drop-in helper: a non-opted-in agent produces nothing
/// at all, and a suppressed / read-only / unsafe-to-rewrite settings file turns
/// the plan into `render_only` with an `info` diagnostic naming the file and the
/// key instead of failing.
#[allow(clippy::too_many_arguments)]
fn push_agent_setting(
    plan: &mut AdapterPlan,
    ctx: &PlanContext<'_>,
    detection: &DetectionReport,
    id: &'static str,
    settings: Option<&(PathBuf, PathKind)>,
    format: AgentSettingsFormat,
    path: &[&str],
    value: serde_json::Value,
    expect: Option<serde_json::Value>,
) {
    if !ctx.options.allows_agent_host_write(id) {
        return;
    }
    let Some((target, kind)) = settings else {
        return;
    };
    let key = path.join(".");
    let manual_hint = || manual_setting_hint(format, path, &value, target);
    if !ctx.options.host_writes_allowed(ctx.env) {
        plan.render_only = true;
        plan.diagnostic(
            Diagnostic::info(
                format!("adapter.{id}.settings-render-only"),
                format!(
                    "host writes suppressed; set `{key}` in {} by hand",
                    target.display()
                ),
            )
            .with_hint(manual_hint()),
        );
        return;
    }
    if !kind.is_writable() {
        plan.render_only = true;
        plan.diagnostic(
            Diagnostic::info(
                format!("adapter.{id}.settings-read-only"),
                format!(
                    "{} is {}; set `{key}` by hand",
                    target.display(),
                    kind.label()
                ),
            )
            .with_hint(manual_hint()),
        );
        return;
    }
    if settings_are_unpatchable(detection, target) {
        plan.render_only = true;
        plan.diagnostic(
            Diagnostic::info(
                format!("adapter.{id}.settings-manual"),
                format!(
                    "{} has a shape Kiseki will not rewrite automatically; set `{key}` by hand",
                    target.display()
                ),
            )
            .with_hint(manual_hint()),
        );
        return;
    }
    plan.push(FileOperation::PatchAgentSetting {
        target: target.clone(),
        format,
        path: path.iter().map(|segment| segment.to_string()).collect(),
        value: Some(value),
        expect,
    });
}

/// Pushes the removal (`value: None`) of one activation key / switch, guarded by
/// `expect` so a value the user changed afterwards is never clobbered.
///
/// A settings file that does not exist was never written by Kiseki, so unhook
/// stays silent about it; a settings file Kiseki cannot parse is left alone with
/// an `info` diagnostic instead of failing the unhook transaction.
fn push_agent_setting_removal(
    plan: &mut AdapterPlan,
    detection: &DetectionReport,
    settings: Option<&(PathBuf, PathKind)>,
    format: AgentSettingsFormat,
    path: &[&str],
    expect: Option<serde_json::Value>,
) {
    let Some((target, kind)) = settings else {
        return;
    };
    if *kind == PathKind::Missing {
        return;
    }
    if settings_are_unremovable(detection, target) {
        plan.diagnostic(Diagnostic::info(
            format!("adapter.{}.settings-unhook-skipped", plan.adapter),
            format!(
                "{} has a shape Kiseki will not rewrite automatically; remove `{}` from it by hand",
                target.display(),
                path.join(".")
            ),
        ));
        return;
    }
    plan.push(FileOperation::PatchAgentSetting {
        target: target.clone(),
        format,
        path: path.iter().map(|segment| segment.to_string()).collect(),
        value: None,
        expect,
    });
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
    /// `<opencode config dir>`: `$OPENCODE_CONFIG_DIR`, else
    /// `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`.
    fn config_dir(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("OPENCODE_CONFIG_DIR")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(xdg_config_home(platform)?.join("opencode"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_OPENCODE_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            Self::config_dir(platform)?
                .join("themes")
                .join("kiseki.json"),
        )
    }

    /// Host settings file holding the active theme id. `OPENCODE_TUI_CONFIG`
    /// wins when set, because the host then reads that file instead of
    /// `<config dir>/tui.json`.
    fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("OPENCODE_TUI_CONFIG")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(Self::config_dir(platform)?.join("tui.json"))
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
        let mut notes = vec![
            "Coding Agent TUI: Kiseki activates the `kiseki` theme in OpenCode automatically (`theme` in tui.json); `/theme` stays the manual override"
                .to_string(),
            "only `theme` is written — OpenCode's `theme_mode` / `theme_mode_lock` keys are left untouched"
                .to_string(),
        ];
        // Settings file goes last: `agent_settings_path` reads the last entry.
        let extra_config_paths = agent_settings_entry(
            platform,
            &mut notes,
            Self::settings_path(platform),
            AgentSettingsFormat::Json,
            &[(&["theme"], Some(serde_json::json!("kiseki")))],
        )
        .into_iter()
        .collect();
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths,
            active_in_session: false,
            notes,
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
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_rel,
            ctx,
            detection,
            "select `kiseki` theme inside OpenCode",
        );
        // Activation: OpenCode reads a plain theme id (the basename of
        // `<name>.json`) from `theme` in tui.json.
        let value = serde_json::json!("kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id(),
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["theme"],
            value.clone(),
            Some(value),
        );
        Ok(plan)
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
            detail: "OpenCode theme JSON updated and `theme` set to `kiseki` in tui.json; `/theme` still overrides it".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        push_agent_setting_removal(
            &mut plan,
            detection,
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["theme"],
            Some(serde_json::json!("kiseki")),
        );
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Claude Code (RFC-0007 §7 — native ~/.claude/themes/kiseki.json hot-reload)
// ---------------------------------------------------------------------------

pub struct ClaudeCodeAdapter;

impl ClaudeCodeAdapter {
    /// `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
    fn config_dir(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("CLAUDE_CONFIG_DIR")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(home_dir(platform)?.join(".claude"))
    }

    fn target_path(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("KISEKI_CLAUDE_CODE_THEME_FILE")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(
            Self::config_dir(platform)?
                .join("themes")
                .join("kiseki.json"),
        )
    }

    /// Host settings file: `$CLAUDE_CONFIG_DIR/settings.json`, else
    /// `~/.claude/settings.json`.
    fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        Some(Self::config_dir(platform)?.join("settings.json"))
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
        let config_dir_exists = Self::config_dir(platform).is_some_and(|dir| platform.exists(&dir));
        let installed = platform.which("claude").is_some()
            || path_kind != PathKind::Missing
            || config_dir_exists;
        let mut notes = vec![
            "Coding Agent TUI: Kiseki activates the theme automatically (`theme = \"custom:kiseki\"` in settings.json); run `/theme` in Claude Code to override it by hand"
                .to_string(),
        ];
        // Settings file goes last: `agent_settings_path` reads the last entry.
        let extra_config_paths = agent_settings_entry(
            platform,
            &mut notes,
            Self::settings_path(platform),
            AgentSettingsFormat::Json,
            &[(&["theme"], Some(serde_json::json!("custom:kiseki")))],
        )
        .into_iter()
        .collect();
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths,
            active_in_session: platform.env_var("CLAUDECODE").is_some(),
            notes,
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
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CLAUDE_CODE_JSON,
            ctx,
            detection,
            "run `/theme` in Claude Code and select `Kiseki`",
        );
        // Activation: Claude Code accepts `auto|dark|light|…|custom:<slug>`; an
        // unknown `custom:` slug silently falls back to `dark`, so the slug must
        // match the drop-in file name (`kiseki.json` → `custom:kiseki`).
        let value = serde_json::json!("custom:kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id(),
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["theme"],
            value.clone(),
            Some(value),
        );
        Ok(plan)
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
            detail: "Claude Code hot-reloads ~/.claude/themes/kiseki.json and settings.json now selects `custom:kiseki`; run `/theme` to override".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        push_agent_setting_removal(
            &mut plan,
            detection,
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["theme"],
            Some(serde_json::json!("custom:kiseki")),
        );
        Ok(plan)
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

    /// Host settings file: `$CODEX_HOME/config.toml`, else `~/.codex/config.toml`.
    fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        Some(Self::codex_home(platform)?.join("config.toml"))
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
        let mut notes = vec![
            "Coding Agent TUI: Kiseki activates the theme automatically (`[tui] theme = \"kiseki\"` in config.toml); run `/theme` in Codex CLI to override it by hand"
                .to_string(),
        ];
        // Settings file goes last: `agent_settings_path` reads the last entry.
        // The probe runs the real TOML patch and requires the result to parse,
        // so an inline-table / dotted / multi-line `tui` section degrades the
        // plan to `render_only` instead of corrupting config.toml.
        let extra_config_paths = agent_settings_entry(
            platform,
            &mut notes,
            Self::settings_path(platform),
            AgentSettingsFormat::Toml,
            &[(&["tui", "theme"], Some(serde_json::json!("kiseki")))],
        )
        .into_iter()
        .collect();
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths,
            active_in_session: false,
            notes,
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
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CODEX_TMTHEME,
            ctx,
            detection,
            "run `/theme` in Codex CLI and select `kiseki` (or set `[tui] theme = \"kiseki\"` in ~/.codex/config.toml)",
        );
        // Activation: `[tui] theme` is a real field of Codex's TUI config struct;
        // an unknown name makes the host fall back to its default theme. There
        // are no palette keys in config.toml, so nothing else is written.
        let value = serde_json::json!("kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id(),
            agent_settings_path(detection),
            AgentSettingsFormat::Toml,
            &["tui", "theme"],
            value.clone(),
            Some(value),
        );
        Ok(plan)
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
            detail: "Codex CLI .tmTheme updated and config.toml now sets `[tui] theme = \"kiseki\"`; run `/theme` to override"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        push_agent_setting_removal(
            &mut plan,
            detection,
            agent_settings_path(detection),
            AgentSettingsFormat::Toml,
            &["tui", "theme"],
            Some(serde_json::json!("kiseki")),
        );
        Ok(plan)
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

    /// Host settings file: `<agent-dir>/settings.json`.
    fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        Some(Self::pi_dir(platform)?.join("settings.json"))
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
        let mut notes = vec![
            "Coding Agent TUI: Kiseki activates the theme automatically (`theme = \"kiseki\"` in <agent-dir>/settings.json); `/settings` → Theme stays the manual override"
                .to_string(),
        ];
        let mut extra_config_paths: Vec<(PathBuf, PathKind)> = Self::hud_path(platform)
            .map(|hud| {
                let kind = platform.inspect(&hud);
                vec![(hud, kind)]
            })
            .unwrap_or_default();
        // Settings file goes last: `agent_settings_path` reads the last entry,
        // while the HUD drop-in keeps the first slot.
        extra_config_paths.extend(agent_settings_entry(
            platform,
            &mut notes,
            Self::settings_path(platform),
            AgentSettingsFormat::Json,
            &[(&["theme"], Some(serde_json::json!("kiseki")))],
        ));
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
            notes,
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
        // Activation: Pi persists the `/settings` → Theme choice to `theme` in
        // settings.json; unset means `system`.
        let value = serde_json::json!("kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id(),
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["theme"],
            value.clone(),
            Some(value),
        );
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
            detail: "Pi Coding Agent hot-reloads ~/.pi/agent/themes/kiseki.json and settings.json now sets `theme = \"kiseki\"`".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        let settings = agent_settings_path(detection);
        for (extra, kind) in &detection.extra_config_paths {
            // The settings file is never removed as a file — only its
            // activation key is, and only when it still holds our value.
            if settings.is_some_and(|(settings_path, _)| settings_path == extra) {
                continue;
            }
            if *kind != PathKind::Missing {
                plan.push(FileOperation::RemoveHostFile {
                    target: extra.clone(),
                });
            }
        }
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings,
            AgentSettingsFormat::Json,
            &["theme"],
            Some(serde_json::json!("kiseki")),
        );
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
        let mut notes = vec![
            "Coding Agent TUI: lossless JSON patch of ui.customThemes.Kiseki + ui.theme in ~/.gemini/settings.json".to_string(),
            "transparent mode additionally sets `ui.useBackgroundColor = false`, because Gemini paints solid backgrounds behind the input box and user message bubbles".to_string(),
        ];
        if let Some(settings) = config_path.as_deref() {
            // `plan()` cannot read the file, so probe the one key this adapter
            // adds through `patch_agent_setting` (the CST patch above has its
            // own validation in `validate()`).
            note_unpatchable_agent_settings(
                platform,
                &mut notes,
                settings,
                AgentSettingsFormat::Json,
                &[(
                    &["ui", "useBackgroundColor"],
                    Some(serde_json::json!(false)),
                )],
            );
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
        // Transparency switch. The compiled gemini-family artefact emits solid
        // colours for BOTH surface modes (`resolveColor("none")` is `undefined`
        // in this host, so a `"none"` value would silently fall back to the
        // built-in theme), which means the artefact can never signal
        // transparency — the resolved theme is the only signal available here.
        if ctx.theme.effective_agent_surface.is_transparent() {
            let settings = config_path_entry(detection);
            let value = serde_json::json!(false);
            push_agent_setting(
                &mut plan,
                ctx,
                detection,
                self.id(),
                settings.as_ref(),
                AgentSettingsFormat::Json,
                &["ui", "useBackgroundColor"],
                value.clone(),
                Some(value),
            );
        }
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
            detail: "Gemini CLI settings.json updated (`ui.customThemes.Kiseki`, `ui.theme`, and `ui.useBackgroundColor` in transparent mode); restart Gemini CLI or run `/theme`".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id());
        let Some(target) = detection.config_path.as_ref() else {
            return Ok(plan);
        };
        if detection.path_kind == PathKind::Missing {
            return Ok(plan);
        }
        // Remove the transparency switch first so `unhook_gemini_cli_settings`
        // can still drop an `ui` object that becomes empty afterwards.
        //
        // Caveat: a `ui.useBackgroundColor = false` the user set themselves is
        // indistinguishable from the one Kiseki wrote, so unhook removes both.
        let settings = config_path_entry(detection);
        if settings_are_unremovable(detection, target) {
            // A settings file Kiseki cannot parse must not fail the unhook
            // transaction: `unhook_gemini_cli_settings` parses it as JSONC too.
            plan.diagnostic(Diagnostic::info(
                format!("adapter.{}.settings-unhook-skipped", self.id()),
                format!(
                    "{} has a shape Kiseki will not rewrite automatically; remove `ui.theme`, `ui.customThemes.Kiseki` and `ui.useBackgroundColor` from it by hand",
                    target.display()
                ),
            ));
            return Ok(plan);
        }
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings.as_ref(),
            AgentSettingsFormat::Json,
            &["ui", "useBackgroundColor"],
            Some(serde_json::json!(false)),
        );
        plan.push(FileOperation::UnhookGeminiCliSettings {
            target: target.clone(),
        });
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Charm Crush (RFC-0007 §7 — native $XDG_CONFIG_HOME/crush/themes/kiseki.json)
// ---------------------------------------------------------------------------

pub struct CrushAdapter;

impl CrushAdapter {
    /// `$CRUSH_GLOBAL_CONFIG`, else `$XDG_CONFIG_HOME/crush`, else
    /// `~/.config/crush`.
    fn crush_dir(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("CRUSH_GLOBAL_CONFIG")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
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

    /// Host settings file: `$CRUSH_GLOBAL_CONFIG/crush.json`, else
    /// `~/.config/crush/crush.json`.
    fn settings_path(platform: &dyn Platform) -> Option<PathBuf> {
        Some(Self::crush_dir(platform)?.join("crush.json"))
    }

    /// Every location where a newer `crushrc` config may live. `crushrc` has a
    /// higher priority than `crush.json`, so it can silently override whatever
    /// Kiseki writes.
    fn crushrc_candidates(platform: &dyn Platform) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Some(dir) = Self::crush_dir(platform) {
            paths.push(dir.join("crushrc"));
        }
        if let Some(default_dir) = home_dir(platform).map(|home| home.join(".config").join("crush"))
        {
            let candidate = default_dir.join("crushrc");
            if !paths.contains(&candidate) {
                paths.push(candidate);
            }
        }
        paths.push(PathBuf::from(".crushrc"));
        paths.push(PathBuf::from("crushrc"));
        paths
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
        let mut notes = vec![
            "Coding Agent TUI: drop-in theme at ~/.config/crush/themes/kiseki.json; Kiseki activates it automatically (`options.tui.active_theme` in crush.json)".to_string(),
            "transparent mode additionally sets `options.tui.transparent = true` — Crush theme palettes reject \"none\"/\"transparent\" colours, so this global switch is the only way to get a see-through UI".to_string(),
        ];
        let crushrc: Vec<PathBuf> = Self::crushrc_candidates(platform)
            .into_iter()
            .filter(|candidate| platform.exists(candidate))
            .collect();
        if !crushrc.is_empty() {
            notes.push(format!(
                "a newer `crushrc` config takes priority over crush.json and overrides Kiseki's writes: {} — remove its `active_theme` / `transparent` keys or edit them by hand",
                crushrc
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        // Settings file goes last: `agent_settings_path` reads the last entry.
        let extra_config_paths = agent_settings_entry(
            platform,
            &mut notes,
            Self::settings_path(platform),
            AgentSettingsFormat::Json,
            &[
                (
                    &["options", "tui", "active_theme"],
                    Some(serde_json::json!("kiseki")),
                ),
                (
                    &["options", "tui", "transparent"],
                    Some(serde_json::json!(true)),
                ),
            ],
        )
        .into_iter()
        .collect();
        Ok(DetectionReport {
            installed,
            version: None,
            config_path,
            path_kind,
            extra_config_paths,
            active_in_session: false,
            notes,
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
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_CRUSH_JSON,
            ctx,
            detection,
            "select `kiseki` in Charm Crush theme settings",
        );
        // Activation: Crush 0.105.0 only knows `options.tui.active_theme`
        // (the legacy `options.tui.theme` string does not exist and unknown
        // config keys are silently ignored).
        let settings = agent_settings_path(detection);
        let active_theme = serde_json::json!("kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id(),
            settings,
            AgentSettingsFormat::Json,
            &["options", "tui", "active_theme"],
            active_theme.clone(),
            Some(active_theme),
        );
        // Transparency switch, transparent mode only: Crush theme palettes have
        // no legal "none"/"transparent" colour, so the theme alone can never be
        // see-through.
        if ctx.theme.effective_agent_surface.is_transparent() {
            let transparent = serde_json::json!(true);
            push_agent_setting(
                &mut plan,
                ctx,
                detection,
                self.id(),
                settings,
                AgentSettingsFormat::Json,
                &["options", "tui", "transparent"],
                transparent.clone(),
                Some(transparent),
            );
        }
        Ok(plan)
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
            detail: "Charm Crush theme file updated (~/.config/crush/themes/kiseki.json) and crush.json now selects `options.tui.active_theme = \"kiseki\"`"
                .to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        let settings = agent_settings_path(detection);
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings,
            AgentSettingsFormat::Json,
            &["options", "tui", "active_theme"],
            Some(serde_json::json!("kiseki")),
        );
        // Caveat: a `transparent = true` the user set themselves is
        // indistinguishable from the one Kiseki wrote, so unhook removes both.
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings,
            AgentSettingsFormat::Json,
            &["options", "tui", "transparent"],
            Some(serde_json::json!(true)),
        );
        Ok(plan)
    }
}

// ---------------------------------------------------------------------------
// Antigravity CLI (`agy`) (native schemes since 1.6.1)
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

    const HINT: &str =
        "Use /theme kiseki in agy 1.6.1+ or set colorScheme to terminal on older versions";
    const CONFLICT: &str = "An existing themes/kiseki.json does not match the Kiseki theme format";

    fn is_kiseki_theme(content: &str) -> bool {
        serde_json::from_str::<serde_json::Value>(content).is_ok_and(|doc| {
            doc["name"] == "kiseki" && doc["colors"].is_object() && doc["code"].is_object()
        })
    }

    fn has_conflict(report: &DetectionReport) -> bool {
        report.notes.iter().any(|note| note == Self::CONFLICT)
    }

    pub fn color_scheme(platform: &dyn Platform) -> Option<String> {
        let raw = platform
            .read_to_string(&Self::settings_path(platform)?)
            .ok()??;
        let settings = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            &raw,
            &jsonc_parser::ParseOptions::default(),
        )
        .ok()?;
        Some(settings["colorScheme"].as_str()?.to_owned())
    }

    pub fn activation_issue(
        report: &DetectionReport,
        lang: kiseki_types::Lang,
    ) -> Option<&'static str> {
        if Self::has_conflict(report) {
            return Some(lang.pick(
                "themes/kiseki.json 已被其他主题占用，请先将其移到其他位置",
                "Move the existing themes/kiseki.json before installing the Kiseki theme",
            ));
        }
        if !Self::supports_themes(report) {
            return Some(lang.pick(
                "原生主题需要 agy 1.6.1+，请运行 agy update。旧版可设置 colorScheme = terminal",
                "Native themes need agy 1.6.1+. Run agy update or set colorScheme to terminal on older versions",
            ));
        }
        None
    }

    fn supports_themes(report: &DetectionReport) -> bool {
        report
            .version
            .as_deref()
            .and_then(|v| semver::Version::parse(v).ok())
            .is_some_and(|v| v >= semver::Version::new(1, 6, 1))
    }

    fn inspect_host(platform: &dyn Platform, probe_version: bool) -> DetectionReport {
        let settings = Self::settings_path(platform);
        let config_path = settings
            .as_ref()
            .map(|path| path.with_file_name("themes").join("kiseki.json"));
        let binary = platform.which("agy");
        let installed = binary.is_some()
            || settings.as_deref().is_some_and(|p| platform.exists(p))
            || config_path.as_deref().is_some_and(|p| platform.exists(p));
        let version = binary.filter(|_| probe_version).and_then(|path| {
            let output = platform.run(path.to_str()?, &["--version"]).ok()?;
            if !output.success() {
                return None;
            }
            output
                .stdout
                .split_whitespace()
                .chain(output.stderr.split_whitespace())
                .map(|s| s.trim_start_matches('v'))
                .find(|s| semver::Version::parse(s).is_ok())
                .map(str::to_owned)
        });
        let mut notes = vec![Self::HINT.to_owned()];
        // Uninstall visits every adapter, including hosts that were never selected.
        if let Some(path) = &config_path {
            if platform.exists(path)
                && !matches!(
                    platform.read_to_string(path), Ok(Some(text)) if Self::is_kiseki_theme(&text)
                )
            {
                notes.push(Self::CONFLICT.to_owned());
            }
        }
        let extra_config_paths = agent_settings_entry(
            platform,
            &mut notes,
            settings,
            AgentSettingsFormat::Json,
            &[(&["colorScheme"], Some(serde_json::json!("kiseki")))],
        )
        .into_iter()
        .collect();
        DetectionReport {
            installed,
            version,
            path_kind: config_path
                .as_deref()
                .map(|p| platform.inspect(p))
                .unwrap_or(PathKind::Missing),
            config_path,
            extra_config_paths,
            active_in_session: false,
            notes,
        }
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
        IntegrationTier::Tier2OptInArtifact
    }

    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        Ok(Self::inspect_host(platform, true))
    }

    fn detect_for_plan(
        &self,
        env: &EnvContext,
        platform: &dyn Platform,
        options: &crate::PlanOptions,
    ) -> Result<DetectionReport> {
        let probe = options.allows_agent_host_write(self.id()) && options.host_writes_allowed(env);
        Ok(Self::inspect_host(platform, probe))
    }

    fn capabilities(&self, detection: &DetectionReport, _e: &EnvContext) -> CapabilityFlags {
        if Self::supports_themes(detection) {
            CapabilityFlags::TRUECOLOR | CapabilityFlags::HOT_RELOAD_WATCH
        } else {
            CapabilityFlags::PALETTE_16 | CapabilityFlags::TRUECOLOR
        }
    }

    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _caps: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        if ctx.options.allows_agent_host_write(self.id())
            && ctx.options.host_writes_allowed(ctx.env)
        {
            let blocker = if Self::has_conflict(detection) {
                Some(Diagnostic::warning(
                    "adapter.agy.theme-conflict",
                    Self::CONFLICT,
                ))
            } else if !Self::supports_themes(detection) {
                let version = detection.version.as_deref().unwrap_or("unknown");
                Some(Diagnostic::info(
                    "adapter.agy.version",
                    format!("Native themes require agy 1.6.1+ (detected {version}). Only agents/agy.json was generated."),
                ).with_hint(Self::HINT))
            } else {
                None
            };
            if let Some(reason) = blocker {
                let mut plan = AdapterPlan::new(self.id());
                plan.add_generated(ctx.artifacts, artifact_names::AGENTS_AGY_JSON);
                plan.render_only = true;
                plan.diagnostic(reason);
                return Ok(plan);
            }
        }
        let mut plan = plan_agent_drop_in_theme(
            self.id(),
            artifact_names::AGENTS_AGY_JSON,
            ctx,
            detection,
            Self::HINT,
        );
        if plan
            .host_writes()
            .any(|op| matches!(op, FileOperation::WriteHostFile { .. }))
        {
            let value = serde_json::json!("kiseki");
            push_agent_setting(
                &mut plan,
                ctx,
                detection,
                self.id(),
                agent_settings_path(detection),
                AgentSettingsFormat::Json,
                &["colorScheme"],
                value.clone(),
                Some(value),
            );
        }
        Ok(plan)
    }

    fn validate(&self, plan: &AdapterPlan, _pl: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        for (path, content) in plan.generated_writes() {
            if path == artifact_names::AGENTS_AGY_JSON && !Self::is_kiseki_theme(content) {
                report.push(Diagnostic::error(
                    "adapter.agy.invalid-theme",
                    "generated agents/agy.json must contain the kiseki scheme with colors and code objects",
                ));
            }
        }
        Ok(report)
    }

    fn reload(
        &self,
        detection: &DetectionReport,
        caps: CapabilityFlags,
        _pl: &dyn Platform,
    ) -> Result<ReloadOutcome> {
        if Self::has_conflict(detection) {
            return Ok(ReloadOutcome::Skipped {
                detail: Self::CONFLICT.to_owned(),
            });
        }
        if !caps.contains(CapabilityFlags::HOT_RELOAD_WATCH) {
            return Ok(ReloadOutcome::Skipped {
                detail: Self::HINT.to_owned(),
            });
        }
        Ok(ReloadOutcome::AutoReload {
            detail: "agy watches active themes; run '/theme kiseki' to switch and restart for fenced Markdown code blocks".to_string(),
        })
    }

    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _p: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        if Self::has_conflict(detection) || detection.path_kind == PathKind::Missing {
            return Ok(AdapterPlan::new(self.id()));
        }
        let mut plan = plan_drop_in_unhook(self.id(), detection);
        push_agent_setting_removal(
            &mut plan,
            detection,
            agent_settings_path(detection),
            AgentSettingsFormat::Json,
            &["colorScheme"],
            Some(serde_json::json!("kiseki")),
        );
        Ok(plan)
    }
}

/// Host that inlines the compiled theme straight into its own settings file
/// (there is no drop-in theme file for these hosts).
#[derive(Clone, Copy)]
struct InlineThemeSettings {
    /// Generated artefact holding the theme object.
    artifact: &'static str,
    /// Resolves the host settings file.
    settings: fn(&dyn Platform) -> Option<PathBuf>,
    /// Diagnostic code used when the generated theme is unusable.
    diag_code: &'static str,
}

pub(crate) struct PaletteAgentAdapter {
    id: &'static str,
    name: &'static str,
    commands: &'static [&'static str],
    hint: &'static str,
    /// `Some` for the hosts that inline the theme into their own settings file
    /// (Qoder CLI, Qwen Code); `None` for pure ANSI-passthrough hosts.
    inline: Option<InlineThemeSettings>,
}

impl PaletteAgentAdapter {
    pub const QODER: Self = Self {
        id: "qoder",
        name: "Qoder CLI",
        commands: &["qoder", "qodercli"],
        hint: "Select ANSI in /theme to use the terminal palette",
        inline: Some(InlineThemeSettings {
            artifact: artifact_names::AGENTS_QODER_JSON,
            settings: Self::qoder_settings,
            diag_code: "adapter.qoder.invalid-theme",
        }),
    };
    pub const QWEN: Self = Self {
        id: "qwen-code",
        name: "Qwen Code",
        commands: &["qwen"],
        hint: Self::QODER.hint,
        inline: Some(InlineThemeSettings {
            artifact: artifact_names::AGENTS_QWEN_CODE_JSON,
            settings: Self::qwen_settings,
            diag_code: "adapter.qwen-code.invalid-theme",
        }),
    };
    pub const COPILOT: Self = Self {
        id: "copilot",
        name: "GitHub Copilot CLI",
        commands: &["copilot"],
        hint: "Use /theme default; fixed-color elements follow Copilot's own theme",
        inline: None,
    };

    /// `$QODER_CONFIG_DIR/settings.json`, else `~/.qoder/settings.json`.
    fn qoder_settings(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("QODER_CONFIG_DIR")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit).join("settings.json"));
        }
        Some(home_dir(platform)?.join(".qoder").join("settings.json"))
    }

    /// `QWEN_CODE_SYSTEM_SETTINGS_PATH` when set and non-empty, else the user
    /// path `~/.qwen/settings.json`.
    fn qwen_settings(platform: &dyn Platform) -> Option<PathBuf> {
        if let Some(explicit) = platform
            .env_var("QWEN_CODE_SYSTEM_SETTINGS_PATH")
            .filter(|v| !v.trim().is_empty())
        {
            return Some(PathBuf::from(explicit));
        }
        Some(home_dir(platform)?.join(".qwen").join("settings.json"))
    }

    /// Notes shared by both inline-settings hosts.
    fn inline_notes(&self) -> Vec<String> {
        let mut notes = vec![
            format!(
                "Coding Agent TUI: Kiseki inlines the compiled theme into {} (`ui.customThemes.Kiseki`) and pins `ui.theme = \"Kiseki\"`; `/theme` still shows the host's own picker",
                self.name
            ),
            "pinning `ui.theme` disables the host's own `/theme` picker — delete the `ui.theme` key by hand to switch back to another theme".to_string(),
        ];
        if self.id == "qoder" {
            notes.push(
                "Qoder replaces Background / DarkGray / InputBackground / MessageBackground / FocusBackground with the real terminal background for non-ANSI custom themes whose background equals the terminal background, so transparency is automatic — Kiseki emits no ANSI theme and needs no transparency switch for Qoder"
                    .to_string(),
            );
        }
        notes
    }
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
        match self.inline {
            Some(_) => IntegrationTier::Tier2OptInArtifact,
            None => IntegrationTier::Tier3AnsiPassthrough,
        }
    }
    fn detect(&self, _env: &EnvContext, platform: &dyn Platform) -> Result<DetectionReport> {
        let Some(inline) = self.inline else {
            return Ok(DetectionReport {
                installed: self
                    .commands
                    .iter()
                    .any(|cmd| platform.which(cmd).is_some()),
                ..DetectionReport::not_installed(self.hint)
            });
        };
        // These hosts have no theme drop-in at all: the settings file *is* the
        // config path, and nothing goes into `extra_config_paths`.
        let config_path = (inline.settings)(platform);
        let path_kind = config_path
            .as_deref()
            .map(|p| platform.inspect(p))
            .unwrap_or(PathKind::Missing);
        let installed = self
            .commands
            .iter()
            .any(|cmd| platform.which(cmd).is_some())
            || path_kind != PathKind::Missing;
        let mut notes = self.inline_notes();
        if let Some(settings) = config_path.as_deref() {
            note_unpatchable_agent_settings(
                platform,
                &mut notes,
                settings,
                AgentSettingsFormat::Json,
                &[
                    (&["ui", "customThemes", "Kiseki"], None),
                    (&["ui", "theme"], Some(serde_json::json!("Kiseki"))),
                ],
            );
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
        match self.inline {
            Some(_) => CapabilityFlags::TRUECOLOR,
            None => CapabilityFlags::PALETTE_16,
        }
    }
    fn plan(
        &self,
        ctx: &PlanContext<'_>,
        detection: &DetectionReport,
        _: CapabilityFlags,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id);
        let Some(inline) = self.inline else {
            return Ok(plan);
        };
        if !ctx.options.allows_agent_host_write(self.id) {
            return Ok(plan);
        }
        plan.add_generated(ctx.artifacts, inline.artifact);
        let Some(raw) = ctx.artifacts.get(inline.artifact) else {
            return Ok(plan);
        };
        let theme: serde_json::Value = match serde_json::from_str(raw) {
            Ok(value) => value,
            Err(err) => {
                // Never fail the plan: the theme object cannot be embedded, so
                // the host files stay untouched.
                plan.render_only = true;
                plan.diagnostic(Diagnostic::error(
                    inline.diag_code,
                    format!("generated {} is not valid JSON: {err}", inline.artifact),
                ));
                return Ok(plan);
            }
        };
        let settings = config_path_entry(detection);
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id,
            settings.as_ref(),
            AgentSettingsFormat::Json,
            &["ui", "customThemes", "Kiseki"],
            theme,
            None,
        );
        let pinned = serde_json::json!("Kiseki");
        push_agent_setting(
            &mut plan,
            ctx,
            detection,
            self.id,
            settings.as_ref(),
            AgentSettingsFormat::Json,
            &["ui", "theme"],
            pinned.clone(),
            Some(pinned),
        );
        Ok(plan)
    }
    fn validate(&self, plan: &AdapterPlan, _: &dyn Platform) -> Result<ValidationReport> {
        let mut report = ValidationReport::ok();
        let Some(inline) = self.inline else {
            return Ok(report);
        };
        for (path, content) in plan.generated_writes() {
            if path != inline.artifact {
                continue;
            }
            let usable = serde_json::from_str::<serde_json::Value>(content)
                .ok()
                .is_some_and(|theme| {
                    theme.get("name").and_then(|v| v.as_str()) == Some("Kiseki")
                        && theme.get("type").and_then(|v| v.as_str()) == Some("custom")
                });
            if !usable {
                report.push(Diagnostic::error(
                    inline.diag_code,
                    format!(
                        "generated {} must be a custom theme declaring \"name\": \"Kiseki\" and \"type\": \"custom\"",
                        inline.artifact
                    ),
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
        match self.inline {
            Some(_) => Ok(ReloadOutcome::AutoReload {
                detail: format!(
                    "{} re-reads settings.json (`ui.customThemes.Kiseki` + `ui.theme`); Qoder also honours `ui.autoThemeSwitching`",
                    self.name
                ),
            }),
            None => Ok(ReloadOutcome::Skipped {
                detail: self.hint.into(),
            }),
        }
    }
    fn plan_unhook(
        &self,
        detection: &DetectionReport,
        _: &kiseki_platform::KisekiPaths,
    ) -> Result<AdapterPlan> {
        let mut plan = AdapterPlan::new(self.id);
        if self.inline.is_none() {
            return Ok(plan);
        }
        let settings = config_path_entry(detection);
        // The theme object is ours alone, so it is deleted unconditionally; the
        // pinned `ui.theme` is only removed while it still says `Kiseki`.
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings.as_ref(),
            AgentSettingsFormat::Json,
            &["ui", "customThemes", "Kiseki"],
            None,
        );
        push_agent_setting_removal(
            &mut plan,
            detection,
            settings.as_ref(),
            AgentSettingsFormat::Json,
            &["ui", "theme"],
            Some(serde_json::json!("Kiseki")),
        );
        Ok(plan)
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
        // Qoder CLI and Qwen Code are real Tier 2 adapters now (they inline the
        // theme into their own settings file — see
        // `inline_theme_adapters_own_their_host_settings_file`), so only the
        // pure ANSI-passthrough host is left here.
        for adapter in [PaletteAgentAdapter::COPILOT] {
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
            // The drop-in theme file plus the host's own activation key.
            let host_writes: Vec<_> = plan.host_writes().collect();
            assert!(host_writes.iter().any(|op| matches!(
                op,
                FileOperation::WriteHostFile { target: path, content }
                    if path == &target && Some(content.as_str()) == output.artifacts.get(artifact)
            )));
            assert!(host_writes.iter().all(|op| matches!(
                op,
                FileOperation::WriteHostFile { .. } | FileOperation::PatchAgentSetting { .. }
            )));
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
        let copilot = registry.by_id("copilot").unwrap();
        let detection = copilot.detect(&env, &platform).unwrap();
        let caps = copilot.capabilities(&detection, &env);
        assert_eq!(copilot.tier(), IntegrationTier::Tier3AnsiPassthrough);
        assert_eq!(caps, CapabilityFlags::PALETTE_16);
        let opts = PlanOptions {
            explicit_only: true,
            only: vec!["copilot".to_string()],
            ..PlanOptions::default()
        };
        let ctx = PlanContext {
            options: &opts,
            ..default_ctx
        };
        assert!(copilot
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

    // -----------------------------------------------------------------------
    // Host theme-activation keys + transparency switches
    // -----------------------------------------------------------------------

    type SettingOp = (
        PathBuf,
        AgentSettingsFormat,
        Vec<String>,
        Option<serde_json::Value>,
        Option<serde_json::Value>,
    );

    fn setting_ops(plan: &AdapterPlan) -> Vec<SettingOp> {
        plan.operations
            .iter()
            .filter_map(|op| match op {
                FileOperation::PatchAgentSetting {
                    target,
                    format,
                    path,
                    value,
                    expect,
                } => Some((
                    target.clone(),
                    *format,
                    path.clone(),
                    value.clone(),
                    expect.clone(),
                )),
                _ => None,
            })
            .collect()
    }

    fn setting_op(plan: &AdapterPlan, key: &str) -> SettingOp {
        setting_ops(plan)
            .into_iter()
            .find(|op| op.2.join(".") == key)
            .unwrap_or_else(|| panic!("plan has no PatchAgentSetting for `{key}`"))
    }

    fn has_setting_op(plan: &AdapterPlan, key: &str) -> bool {
        setting_ops(plan).iter().any(|op| op.2.join(".") == key)
    }

    #[test]
    fn agent_activation_keys_are_written_next_to_the_drop_in_theme() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        platform.set_env(
            "PI_CODING_AGENT_DIR",
            dir.path().join("pi-agent").to_str().unwrap(),
        );
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let env = EnvContext::default();
        let options = PlanOptions {
            agent_targets: vec![
                "opencode".to_string(),
                "claude-code".to_string(),
                "codex".to_string(),
                "pi".to_string(),
            ],
            ..PlanOptions::default()
        };
        let ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            options: &options,
            env: &env,
            paths: platform.paths(),
        };
        for (adapter, settings, format, key, value) in [
            (
                &OpenCodeAdapter as &dyn Adapter,
                dir.path().join(".config/opencode/tui.json"),
                AgentSettingsFormat::Json,
                "theme",
                serde_json::json!("kiseki"),
            ),
            (
                &ClaudeCodeAdapter,
                dir.path().join(".claude/settings.json"),
                AgentSettingsFormat::Json,
                "theme",
                serde_json::json!("custom:kiseki"),
            ),
            (
                &CodexAdapter,
                dir.path().join(".codex/config.toml"),
                AgentSettingsFormat::Toml,
                "tui.theme",
                serde_json::json!("kiseki"),
            ),
            (
                &PiAdapter,
                dir.path().join("pi-agent/settings.json"),
                AgentSettingsFormat::Json,
                "theme",
                serde_json::json!("kiseki"),
            ),
        ] {
            let detection = adapter.detect(&env, &platform).unwrap();
            let caps = adapter.capabilities(&detection, &env);
            // The drop-in theme file stays `config_path`; the host settings file
            // is the last `extra_config_paths` entry.
            assert!(detection.config_path.is_some(), "{}", adapter.id());
            assert_eq!(
                agent_settings_path(&detection).map(|(path, _)| path.clone()),
                Some(settings.clone()),
                "{}",
                adapter.id()
            );
            let plan = adapter.plan(&ctx, &detection, caps).unwrap();
            assert!(!plan.render_only, "{}", adapter.id());
            let op = setting_op(&plan, key);
            assert_eq!(op.0, settings, "{}", adapter.id());
            assert_eq!(op.1, format, "{}", adapter.id());
            assert_eq!(op.3, Some(value.clone()), "{}", adapter.id());
            assert_eq!(op.4, Some(value), "{}", adapter.id());
            // The drop-in theme file is still planned.
            assert!(
                plan.operations.iter().any(|op| matches!(
                    op,
                    FileOperation::WriteHostFile { target, .. }
                        if Some(target) == detection.config_path.as_ref()
                )),
                "{}",
                adapter.id()
            );
        }
    }

    #[test]
    fn codex_settings_patch_degrades_to_render_only_when_config_toml_is_unsafe() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        // Chained `join` per component: the adapter builds this path the same
        // way, and `Path` equality is component-wise while `display()` is not,
        // so a single `.codex/config.toml` argument would produce a
        // mixed-separator string on Windows and never match the marker note.
        let settings = dir.path().join(".codex").join("config.toml");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        // An inline `tui` table cannot be rewritten by the line-based TOML
        // patch: appending a `[tui]` header would produce a document that no
        // longer parses, so the plan must degrade instead of failing.
        std::fs::write(&settings, "model = \"gpt-5\"\ntui = { theme = \"dark\" }\n").unwrap();
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let env = EnvContext::default();
        let options = PlanOptions {
            agent_targets: vec!["codex".to_string()],
            ..PlanOptions::default()
        };
        let ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            options: &options,
            env: &env,
            paths: platform.paths(),
        };
        let detection = CodexAdapter.detect(&env, &platform).unwrap();
        assert!(settings_are_unpatchable(&detection, &settings));
        let caps = CodexAdapter.capabilities(&detection, &env);
        let plan = CodexAdapter.plan(&ctx, &detection, caps).unwrap();
        assert!(plan.render_only);
        assert!(!plan.has_fatal());
        assert!(!has_setting_op(&plan, "tui.theme"));
        let manual = plan
            .diagnostics
            .items
            .iter()
            .find(|item| item.code == "adapter.codex.settings-manual")
            .expect("manual diagnostic");
        assert!(manual
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("[tui] theme = \"kiseki\"")));
        // The compiled theme artefact is still planned.
        assert!(plan.has_generated(artifact_names::AGENTS_CODEX_TMTHEME));

        // A plain `[tui]` table is patchable.
        std::fs::write(&settings, "model = \"gpt-5\"\n\n[tui]\ntheme = \"dark\"\n").unwrap();
        let detection = CodexAdapter.detect(&env, &platform).unwrap();
        assert!(!settings_are_unpatchable(&detection, &settings));
        let plan = CodexAdapter.plan(&ctx, &detection, caps).unwrap();
        assert!(!plan.render_only);
        assert_eq!(
            setting_op(&plan, "tui.theme").3,
            Some(serde_json::json!("kiseki"))
        );
    }

    #[test]
    fn transparent_switches_are_only_emitted_for_a_transparent_agent_surface() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let solid = ResolvedTheme {
            effective_agent_surface: kiseki_schema::AgentTokenSurfaceMode::Solid,
            ..resolved_theme()
        };
        let transparent = ResolvedTheme {
            effective_agent_surface: kiseki_schema::AgentTokenSurfaceMode::Transparent,
            ..resolved_theme()
        };
        let output = compile(&CompileInput::new(
            &solid,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let env = EnvContext::default();
        let options = PlanOptions {
            agent_targets: vec!["gemini-cli".to_string(), "crush".to_string()],
            ..PlanOptions::default()
        };
        let gemini_detection = GeminiCliAdapter.detect(&env, &platform).unwrap();
        let gemini_caps = GeminiCliAdapter.capabilities(&gemini_detection, &env);
        let crush_detection = CrushAdapter.detect(&env, &platform).unwrap();
        let crush_caps = CrushAdapter.capabilities(&crush_detection, &env);
        for (theme, expect_switch) in [(&solid, false), (&transparent, true)] {
            let ctx = PlanContext {
                theme,
                artifacts: &output.artifacts,
                options: &options,
                env: &env,
                paths: platform.paths(),
            };
            // Gemini CLI: `ui.useBackgroundColor = false`.
            let plan = GeminiCliAdapter
                .plan(&ctx, &gemini_detection, gemini_caps)
                .unwrap();
            assert!(plan
                .operations
                .iter()
                .any(|op| matches!(op, FileOperation::PatchGeminiCliSettings { .. })));
            assert_eq!(
                has_setting_op(&plan, "ui.useBackgroundColor"),
                expect_switch
            );
            if expect_switch {
                let op = setting_op(&plan, "ui.useBackgroundColor");
                assert_eq!(op.3, Some(serde_json::json!(false)));
                assert_eq!(op.4, Some(serde_json::json!(false)));
            }

            // Crush: `options.tui.active_theme` always, `options.tui.transparent`
            // only in transparent mode.
            let plan = CrushAdapter
                .plan(&ctx, &crush_detection, crush_caps)
                .unwrap();
            let activation = setting_op(&plan, "options.tui.active_theme");
            assert_eq!(activation.3, Some(serde_json::json!("kiseki")));
            assert_eq!(activation.4, Some(serde_json::json!("kiseki")));
            assert_eq!(
                has_setting_op(&plan, "options.tui.transparent"),
                expect_switch
            );
            if expect_switch {
                let op = setting_op(&plan, "options.tui.transparent");
                assert_eq!(op.3, Some(serde_json::json!(true)));
                assert_eq!(op.4, Some(serde_json::json!(true)));
            }
        }
    }

    #[test]
    fn unhook_removes_only_the_activation_values_kiseki_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let env = EnvContext::default();
        let settings = dir.path().join(".config/opencode/tui.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(
            &settings,
            "{\n  \"theme\": \"kiseki\",\n  \"theme_mode\": \"dark\"\n}\n",
        )
        .unwrap();
        let detection = OpenCodeAdapter.detect(&env, &platform).unwrap();
        let unhook = OpenCodeAdapter
            .plan_unhook(&detection, platform.paths())
            .unwrap();
        let ops = setting_ops(&unhook);
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].0, settings);
        assert_eq!(ops[0].3, None, "unhook removes the key");
        assert_eq!(
            ops[0].4,
            Some(serde_json::json!("kiseki")),
            "and only while it still holds our value"
        );
        // Applying it removes our value and keeps the user's other keys.
        let cleaned = patch_agent_setting(
            "{\n  \"theme\": \"kiseki\",\n  \"theme_mode\": \"dark\"\n}\n",
            AgentSettingsFormat::Json,
            &["theme".to_string()],
            None,
            Some(&serde_json::json!("kiseki")),
        )
        .unwrap();
        assert!(!cleaned.contains("kiseki") && cleaned.contains("theme_mode"));
        // A theme the user picked afterwards is left alone.
        let untouched = patch_agent_setting(
            "{\n  \"theme\": \"tokyonight\"\n}\n",
            AgentSettingsFormat::Json,
            &["theme".to_string()],
            None,
            Some(&serde_json::json!("kiseki")),
        )
        .unwrap();
        assert!(untouched.contains("tokyonight"));

        // A settings file that does not exist was never written: nothing to undo.
        std::fs::remove_file(&settings).unwrap();
        let missing = OpenCodeAdapter.detect(&env, &platform).unwrap();
        assert!(setting_ops(
            &OpenCodeAdapter
                .plan_unhook(&missing, platform.paths())
                .unwrap()
        )
        .is_empty());

        // Gemini CLI: the switch removal must precede the settings unhook so an
        // `ui` object that becomes empty can still be dropped, and it only
        // applies while the value is `false`.
        let gemini_settings = dir.path().join(".gemini/settings.json");
        std::fs::create_dir_all(gemini_settings.parent().unwrap()).unwrap();
        std::fs::write(
            &gemini_settings,
            "{\n  \"ui\": {\n    \"theme\": \"Kiseki\",\n    \"useBackgroundColor\": false\n  }\n}\n",
        )
        .unwrap();
        let gemini = GeminiCliAdapter.detect(&env, &platform).unwrap();
        let gemini_unhook = GeminiCliAdapter
            .plan_unhook(&gemini, platform.paths())
            .unwrap();
        assert!(matches!(
            gemini_unhook.operations.first(),
            Some(FileOperation::PatchAgentSetting { path, value: None, expect, .. })
                if path.join(".") == "ui.useBackgroundColor"
                    && expect == &Some(serde_json::json!(false))
        ));
        assert!(matches!(
            gemini_unhook.operations.last(),
            Some(FileOperation::UnhookGeminiCliSettings { .. })
        ));
        let kept = patch_agent_setting(
            "{\n  \"ui\": {\n    \"useBackgroundColor\": true\n  }\n}\n",
            AgentSettingsFormat::Json,
            &["ui".to_string(), "useBackgroundColor".to_string()],
            None,
            Some(&serde_json::json!(false)),
        )
        .unwrap();
        assert!(kept.contains("true"));

        // A settings file Kiseki cannot parse must never fail the unhook
        // transaction: it is left alone with an `info` diagnostic instead.
        std::fs::write(&settings, "{ not json").unwrap();
        let broken = OpenCodeAdapter.detect(&env, &platform).unwrap();
        let broken_unhook = OpenCodeAdapter
            .plan_unhook(&broken, platform.paths())
            .unwrap();
        assert!(setting_ops(&broken_unhook).is_empty());
        assert!(broken_unhook.diagnostics.items.iter().any(|item| item.code
            == "adapter.opencode.settings-unhook-skipped"
            && item.hint.is_none()));
        std::fs::write(&gemini_settings, "{ not json").unwrap();
        let broken_gemini = GeminiCliAdapter.detect(&env, &platform).unwrap();
        let broken_gemini_unhook = GeminiCliAdapter
            .plan_unhook(&broken_gemini, platform.paths())
            .unwrap();
        assert!(broken_gemini_unhook.operations.is_empty());
        assert!(broken_gemini_unhook
            .diagnostics
            .items
            .iter()
            .any(|item| item.code == "adapter.gemini-cli.settings-unhook-skipped"));
    }

    #[test]
    fn crush_reports_a_higher_priority_crushrc() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let env = EnvContext::default();
        // Chained `join` per component so `display()` matches the path the
        // adapter builds (`xdg_config_home().join("crush").join("crushrc")`);
        // a single `.config/crush/crushrc` argument would keep the forward
        // slashes on Windows and the note would never contain this string.
        let crushrc = dir.path().join(".config").join("crush").join("crushrc");
        let before = CrushAdapter.detect(&env, &platform).unwrap();
        assert!(!before
            .notes
            .iter()
            .any(|note| note.contains(&crushrc.display().to_string())));
        std::fs::create_dir_all(crushrc.parent().unwrap()).unwrap();
        std::fs::write(&crushrc, "options.tui.active_theme = \"other\"\n").unwrap();
        let after = CrushAdapter.detect(&env, &platform).unwrap();
        assert!(after.notes.iter().any(|note| note.contains("crushrc")
            && note.contains(&crushrc.display().to_string())
            && note.contains("active_theme")));
    }

    #[test]
    fn inline_theme_adapters_own_their_host_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());
        let theme = resolved_theme();
        let output = compile(&CompileInput::new(
            &theme,
            CompileOptions::new(platform.paths().config_dir(), dir.path()),
        ))
        .unwrap();
        let env = EnvContext::default();
        let defaults = PlanOptions::default();
        let default_ctx = PlanContext {
            theme: &theme,
            artifacts: &output.artifacts,
            options: &defaults,
            env: &env,
            paths: platform.paths(),
        };
        for (adapter, settings, artifact) in [
            (
                PaletteAgentAdapter::QODER,
                dir.path().join(".qoder/settings.json"),
                artifact_names::AGENTS_QODER_JSON,
            ),
            (
                PaletteAgentAdapter::QWEN,
                dir.path().join(".qwen/settings.json"),
                artifact_names::AGENTS_QWEN_CODE_JSON,
            ),
        ] {
            let adapter = &adapter as &dyn Adapter;
            assert_eq!(adapter.kind(), AdapterKind::AgentTui);
            assert_eq!(adapter.tier(), IntegrationTier::Tier2OptInArtifact);

            // No drop-in theme file: the settings file *is* the config path.
            let detection = adapter.detect(&env, &platform).unwrap();
            assert_eq!(detection.config_path.as_ref(), Some(&settings));
            assert!(detection.extra_config_paths.is_empty());
            assert!(!detection.installed);
            let caps = adapter.capabilities(&detection, &env);
            assert!(caps.contains(CapabilityFlags::TRUECOLOR));
            assert!(!caps.contains(CapabilityFlags::PALETTE_16));
            assert!(
                adapter
                    .plan(&default_ctx, &detection, caps)
                    .unwrap()
                    .operations
                    .is_empty(),
                "{} must not write host files without opt-in",
                adapter.id()
            );
            assert!(
                detection
                    .notes
                    .iter()
                    .any(|note| note.contains("/theme") && note.contains("ui.theme")),
                "{} notes must warn about the pinned picker",
                adapter.id()
            );

            std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
            std::fs::write(&settings, "{}\n").unwrap();
            let detection = adapter.detect(&env, &platform).unwrap();
            assert!(detection.installed, "{}", adapter.id());

            let options = PlanOptions {
                agent_targets: vec![adapter.id().to_string()],
                ..PlanOptions::default()
            };
            let ctx = PlanContext {
                options: &options,
                ..default_ctx
            };
            let plan = adapter.plan(&ctx, &detection, caps).unwrap();
            assert!(plan.has_generated(artifact), "{}", adapter.id());
            assert!(!adapter.validate(&plan, &platform).unwrap().has_fatal());
            let ops = setting_ops(&plan);
            assert_eq!(ops.len(), 2, "{}", adapter.id());
            let inlined = setting_op(&plan, "ui.customThemes.Kiseki");
            assert_eq!(inlined.0, settings);
            assert_eq!(
                inlined.3,
                Some(
                    serde_json::from_str::<serde_json::Value>(
                        output.artifacts.get(artifact).unwrap()
                    )
                    .unwrap()
                )
            );
            assert_eq!(inlined.4, None);
            let pinned = setting_op(&plan, "ui.theme");
            assert_eq!(pinned.3, Some(serde_json::json!("Kiseki")));
            assert_eq!(pinned.4, Some(serde_json::json!("Kiseki")));
            assert!(matches!(
                adapter.reload(&detection, caps, &platform).unwrap(),
                ReloadOutcome::AutoReload { .. }
            ));

            let unhook = adapter.plan_unhook(&detection, platform.paths()).unwrap();
            let removals = setting_ops(&unhook);
            assert_eq!(removals.len(), 2, "{}", adapter.id());
            assert_eq!(removals[0].2.join("."), "ui.customThemes.Kiseki");
            assert_eq!(removals[0].3, None);
            assert_eq!(removals[0].4, None, "our own theme object is deleted");
            assert_eq!(removals[1].2.join("."), "ui.theme");
            assert_eq!(removals[1].3, None);
            assert_eq!(removals[1].4, Some(serde_json::json!("Kiseki")));

            // A generated theme that is not a custom `Kiseki` theme is fatal.
            let mut wrong = kiseki_compiler::ArtifactMap::new();
            wrong
                .insert(artifact, "{\"name\":\"Other\",\"type\":\"builtin\"}")
                .unwrap();
            let wrong_ctx = PlanContext {
                artifacts: &wrong,
                ..ctx
            };
            let wrong_plan = adapter.plan(&wrong_ctx, &detection, caps).unwrap();
            assert!(adapter
                .validate(&wrong_plan, &platform)
                .unwrap()
                .has_fatal());

            // An unparseable artefact degrades to `render_only` and pushes no
            // host writes at all.
            let mut garbage = kiseki_compiler::ArtifactMap::new();
            garbage.insert(artifact, "{ not json").unwrap();
            let garbage_ctx = PlanContext {
                artifacts: &garbage,
                ..ctx
            };
            let garbage_plan = adapter.plan(&garbage_ctx, &detection, caps).unwrap();
            assert!(garbage_plan.render_only);
            assert!(garbage_plan.has_fatal());
            assert!(setting_ops(&garbage_plan).is_empty());
        }
    }
}
