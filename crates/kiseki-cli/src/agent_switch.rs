//! Fast in-place terminal auto-switch for Coding Agent sessions
//! (`kiseki agent enter` / `kiseki agent leave`).
//!
//! Uses pre-compiled agent visual artefacts (`generated/agents/wt-visual.json`,
//! `agents/ghostty.conf`, `agents/kitty.conf`, `agents/wezterm.lua`,
//! `agents/alacritty.toml`, `agents/iterm2-visual.json`) so entering/leaving an
//! interactive Coding Agent morphs the active terminal in place across Windows,
//! macOS and Linux without recompiling shaders or writing rollback journals.
//! Concurrent tabs are reference-counted by shell PID, and dead PIDs (for
//! example from a closed tab) are pruned automatically.

use std::path::{Path, PathBuf};

use kiseki_adapters::windows_terminal::wt_settings_path;
use kiseki_compiler::{artifact_names, WtAgentProfilePayload, WtVisualPayload};
use kiseki_platform::{ghostty, KisekiPaths, PathKind, Platform, SyncMode, LOCK_TIMEOUT};
use kiseki_state::{AgentSlotMode, Config, State};
use kiseki_types::{KisekiError, OsKind, Result};
use serde::{Deserialize, Serialize};

const SESSIONS_SCHEMA_VERSION: u32 = 1;

const RESTORE_GHOSTTY: &str = "ghostty.conf";
const RESTORE_KITTY: &str = "kitty.conf";
const RESTORE_WEZTERM: &str = "wezterm.lua";
const RESTORE_ALACRITTY: &str = "alacritty.toml";
const RESTORE_ITERM2: &str = "iterm2-terminal.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionLease {
    pub pid: u32,
    pub agent: String,
    pub started_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionsFile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub sessions: Vec<AgentSessionLease>,
}

fn default_schema_version() -> u32 {
    SESSIONS_SCHEMA_VERSION
}

impl Default for AgentSessionsFile {
    fn default() -> Self {
        Self {
            schema_version: SESSIONS_SCHEMA_VERSION,
            sessions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchOutcome {
    NoOp { reason: &'static str },
    SwitchedToAgent {
        theme_id: String,
        active_sessions: usize,
        terminal_updated: bool,
    },
    KeptAgent { active_sessions: usize },
    RestoredTerminal {
        theme_id: String,
        terminal_updated: bool,
    },
}

/// Loads `agent-sessions.json`, tolerating missing or corrupt documents.
pub fn load_sessions(platform: &dyn Platform, paths: &KisekiPaths) -> AgentSessionsFile {
    let path = paths.agent_sessions_file();
    let Ok(Some(raw)) = platform.read_to_string(&path) else {
        return AgentSessionsFile::default();
    };
    serde_json::from_str::<AgentSessionsFile>(&raw).unwrap_or_default()
}

/// Returns currently alive leases without mutating disk.
pub fn active_live_sessions(platform: &dyn Platform, paths: &KisekiPaths) -> Vec<AgentSessionLease> {
    load_sessions(platform, paths)
        .sessions
        .into_iter()
        .filter(|lease| platform.process_alive(lease.pid))
        .collect()
}

fn save_sessions(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    doc: &AgentSessionsFile,
) -> Result<()> {
    platform.create_dir_all(paths.config_dir())?;
    let encoded =
        serde_json::to_string_pretty(doc).map_err(|error| KisekiError::Json(error.to_string()))?;
    platform.write_preserving_symlinks_with_sync(
        &paths.agent_sessions_file(),
        format!("{encoded}\n").as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Terminal detection helpers (fast, zero-fork)
// ---------------------------------------------------------------------------

fn home_dir(platform: &dyn Platform) -> Option<PathBuf> {
    platform
        .env_var("HOME")
        .or_else(|| platform.env_var("USERPROFILE"))
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
}

fn xdg_config_home(platform: &dyn Platform) -> Option<PathBuf> {
    if let Some(xdg) = platform.env_var("XDG_CONFIG_HOME").filter(|v| !v.trim().is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    home_dir(platform).map(|h| h.join(".config"))
}

fn ghostty_active(platform: &dyn Platform) -> bool {
    if platform.os() == OsKind::Windows {
        return false;
    }
    platform.env_var("TERM_PROGRAM").as_deref() == Some("ghostty")
        || ghostty::default_config_path(platform).is_some_and(|p| platform.exists(&p))
        || ghostty::find_binary(platform).is_some()
}

fn kitty_active(platform: &dyn Platform) -> bool {
    if platform.os() == OsKind::Windows {
        return false;
    }
    if platform.env_var("KITTY_WINDOW_ID").is_some() {
        return true;
    }
    if let Some(explicit) = platform
        .env_var("KISEKI_KITTY_CONFIG")
        .filter(|v| !v.trim().is_empty())
    {
        if platform.exists(Path::new(&explicit)) {
            return true;
        }
    }
    if xdg_config_home(platform)
        .is_some_and(|c| platform.exists(&c.join("kitty").join("kitty.conf")))
    {
        return true;
    }
    if platform.which("kitty").is_some() {
        return true;
    }
    platform.os() == OsKind::MacOs
        && (platform.exists(Path::new("/Applications/kitty.app/Contents/MacOS/kitty"))
            || home_dir(platform).is_some_and(|h| {
                platform.exists(&h.join("Applications/kitty.app/Contents/MacOS/kitty"))
            }))
}

fn wezterm_active(platform: &dyn Platform) -> bool {
    if platform.env_var("TERM_PROGRAM").as_deref() == Some("WezTerm")
        || platform.env_var("WEZTERM_EXECUTABLE").is_some()
    {
        return true;
    }
    if let Some(explicit) = platform
        .env_var("KISEKI_WEZTERM_CONFIG")
        .filter(|v| !v.trim().is_empty())
    {
        if platform.exists(Path::new(&explicit)) {
            return true;
        }
    }
    home_dir(platform).is_some_and(|h| platform.exists(&h.join(".wezterm.lua")))
        || xdg_config_home(platform)
            .is_some_and(|c| platform.exists(&c.join("wezterm").join("wezterm.lua")))
}

fn alacritty_active(platform: &dyn Platform) -> bool {
    if platform.env_var("ALACRITTY_WINDOW_ID").is_some() {
        return true;
    }
    if let Some(explicit) = platform
        .env_var("KISEKI_ALACRITTY_CONFIG")
        .filter(|v| !v.trim().is_empty())
    {
        if platform.exists(Path::new(&explicit)) {
            return true;
        }
    }
    match platform.os() {
        OsKind::Windows => platform
            .env_var("APPDATA")
            .map(PathBuf::from)
            .is_some_and(|a| platform.exists(&a.join("alacritty").join("alacritty.toml"))),
        OsKind::MacOs | OsKind::Linux => xdg_config_home(platform)
            .is_some_and(|c| platform.exists(&c.join("alacritty").join("alacritty.toml"))),
    }
}

fn iterm2_profile_path(platform: &dyn Platform) -> Option<PathBuf> {
    if let Some(explicit) = platform
        .env_var("KISEKI_ITERM2_DYNAMIC_PROFILE")
        .filter(|v| !v.trim().is_empty())
    {
        return Some(PathBuf::from(explicit));
    }
    if platform.os() != OsKind::MacOs {
        return None;
    }
    Some(
        home_dir(platform)?
            .join("Library")
            .join("Application Support")
            .join("iTerm2")
            .join("DynamicProfiles")
            .join("kiseki-terminal.json"),
    )
}

fn reload_kitty(platform: &dyn Platform) {
    if platform.os() == OsKind::Linux && platform.which("pkill").is_none() {
        return;
    }
    let args: &[&str] = if platform.os() == OsKind::MacOs {
        &["-USR1", "-a", "-x", "kitty"]
    } else {
        &["-USR1", "-x", "kitty"]
    };
    let _ = platform.run("pkill", args);
}

// ---------------------------------------------------------------------------
// Per-terminal swap & restore helpers
// ---------------------------------------------------------------------------

fn load_wt_payload(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
    artifact_rel: &str,
) -> Result<Option<WtVisualPayload>> {
    let path = paths.generated(artifact_rel);
    let Some(raw) = platform.read_to_string(&path)? else {
        return Ok(None);
    };
    let mut payload = WtVisualPayload::from_json(&raw)?;
    if config.agent_terminal_profile {
        let profile_path = paths.generated(artifact_names::AGENTS_WT_PROFILE_JSON);
        if let Some(profile_raw) = platform.read_to_string(&profile_path)? {
            if let Ok(agent_profile) = WtAgentProfilePayload::from_json(&profile_raw) {
                payload.agent_profile = Some(agent_profile);
            }
        }
    }
    Ok(Some(payload))
}

fn apply_wt_visual(platform: &dyn Platform, payload: &WtVisualPayload) -> Result<bool> {
    let Some(settings_path) = wt_settings_path(platform) else {
        return Ok(false);
    };
    let kind = platform.inspect(&settings_path);
    if kind == PathKind::Missing || !kind.is_writable() {
        return Ok(false);
    }
    let Some(original) = platform.read_to_string(&settings_path)? else {
        return Ok(false);
    };
    let patched = kiseki_adapters::patch_settings(&original, payload)?;
    if patched == original {
        return Ok(false);
    }
    platform.write_preserving_symlinks_with_sync(
        &settings_path,
        patched.as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    Ok(true)
}

/// Backs up `live_path` into `<config>/agent-switch-restore/<backup_name>` (only
/// if no backup exists yet) and atomically swaps `agent_src` onto `live_path`.
fn swap_include_artifact_to_agent(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    live_rel: &str,
    agent_rel: &str,
    backup_name: &str,
) -> Result<bool> {
    let live_path = paths.generated(live_rel);
    let agent_path = paths.generated(agent_rel);
    let Some(agent_content) = platform.read_to_string(&agent_path)? else {
        return Ok(false);
    };
    let Some(current_content) = platform.read_to_string(&live_path)? else {
        return Ok(false);
    };
    let restore_dir = paths.agent_switch_restore_dir();
    let backup_path = restore_dir.join(backup_name);
    if !platform.exists(&backup_path) {
        platform.create_dir_all(&restore_dir)?;
        platform.write_preserving_symlinks_with_sync(
            &backup_path,
            current_content.as_bytes(),
            SyncMode::AtomicNoSync,
        )?;
    }
    if current_content == agent_content {
        return Ok(false);
    }
    platform.write_preserving_symlinks_with_sync(
        &live_path,
        agent_content.as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    Ok(true)
}

/// Restores `<config>/agent-switch-restore/<backup_name>` back onto `live_rel`
/// and deletes the backup file.
fn restore_include_artifact(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    live_rel: &str,
    backup_name: &str,
) -> Result<bool> {
    let backup_path = paths.agent_switch_restore_dir().join(backup_name);
    let Some(backup_content) = platform.read_to_string(&backup_path)? else {
        return Ok(false);
    };
    let live_path = paths.generated(live_rel);
    let current = platform.read_to_string(&live_path)?;
    let changed = current.as_deref() != Some(backup_content.as_str());
    if changed {
        platform.write_preserving_symlinks_with_sync(
            &live_path,
            backup_content.as_bytes(),
            SyncMode::AtomicNoSync,
        )?;
    }
    platform.remove_file(&backup_path)?;
    Ok(changed)
}

fn extract_iterm2_parent_name(raw_json: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    parsed
        .get("Profiles")?
        .as_array()?
        .first()?
        .get("Dynamic Profile Parent Name")?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn swap_iterm2_to_agent(platform: &dyn Platform, paths: &KisekiPaths) -> Result<bool> {
    let Some(profile_path) = iterm2_profile_path(platform) else {
        return Ok(false);
    };
    let kind = platform.inspect(&profile_path);
    if kind == PathKind::Missing || !kind.is_writable() {
        return Ok(false);
    }
    let Some(current) = platform.read_to_string(&profile_path)? else {
        return Ok(false);
    };
    let Some(agent_raw) =
        platform.read_to_string(&paths.generated(artifact_names::AGENTS_ITERM2_VISUAL_JSON))?
    else {
        return Ok(false);
    };

    let restore_dir = paths.agent_switch_restore_dir();
    let backup_path = restore_dir.join(RESTORE_ITERM2);
    let backup_source = if let Some(existing_backup) = platform.read_to_string(&backup_path)? {
        existing_backup
    } else {
        platform.create_dir_all(&restore_dir)?;
        platform.write_preserving_symlinks_with_sync(
            &backup_path,
            current.as_bytes(),
            SyncMode::AtomicNoSync,
        )?;
        current.clone()
    };

    let target_content = match extract_iterm2_parent_name(&backup_source) {
        Some(parent) => kiseki_compiler::iterm2::with_parent_name(&agent_raw, &parent)?,
        None => agent_raw,
    };
    if current == target_content {
        return Ok(false);
    }
    platform.write_preserving_symlinks_with_sync(
        &profile_path,
        target_content.as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    Ok(true)
}

fn restore_iterm2(platform: &dyn Platform, paths: &KisekiPaths) -> Result<bool> {
    let backup_path = paths.agent_switch_restore_dir().join(RESTORE_ITERM2);
    let Some(backup_content) = platform.read_to_string(&backup_path)? else {
        return Ok(false);
    };
    let mut changed = false;
    if let Some(profile_path) = iterm2_profile_path(platform) {
        let kind = platform.inspect(&profile_path);
        if kind.is_writable() {
            let current = platform.read_to_string(&profile_path)?;
            if current.as_deref() != Some(backup_content.as_str()) {
                platform.write_preserving_symlinks_with_sync(
                    &profile_path,
                    backup_content.as_bytes(),
                    SyncMode::AtomicNoSync,
                )?;
                changed = true;
            }
        }
    }
    platform.remove_file(&backup_path)?;
    Ok(changed)
}

fn clear_restore_backups(platform: &dyn Platform, paths: &KisekiPaths) {
    let dir = paths.agent_switch_restore_dir();
    for name in [
        RESTORE_GHOSTTY,
        RESTORE_KITTY,
        RESTORE_WEZTERM,
        RESTORE_ALACRITTY,
        RESTORE_ITERM2,
    ] {
        let _ = platform.remove_file(&dir.join(name));
    }
}

fn apply_all_terminals_to_agent(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
) -> Result<bool> {
    let mut any_updated = false;

    if config.adapter_enabled("windows-terminal") {
        if let Some(payload) =
            load_wt_payload(platform, paths, config, artifact_names::AGENTS_WT_VISUAL)?
        {
            any_updated |= apply_wt_visual(platform, &payload)?;
        }
    }

    if config.adapter_enabled("ghostty") && ghostty_active(platform) {
        if swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::GHOSTTY_CONF,
            artifact_names::AGENTS_GHOSTTY_CONF,
            RESTORE_GHOSTTY,
        )? {
            let _ = ghostty::reload(platform);
            any_updated = true;
        }
    }

    if config.adapter_enabled("kitty") && kitty_active(platform) {
        if swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::KITTY_CONF,
            artifact_names::AGENTS_KITTY_CONF,
            RESTORE_KITTY,
        )? {
            reload_kitty(platform);
            any_updated = true;
        }
    }

    if config.adapter_enabled("wezterm") && wezterm_active(platform) {
        any_updated |= swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::WEZTERM_LUA,
            artifact_names::AGENTS_WEZTERM_LUA,
            RESTORE_WEZTERM,
        )?;
    }

    if config.adapter_enabled("alacritty") && alacritty_active(platform) {
        any_updated |= swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::ALACRITTY_TOML,
            artifact_names::AGENTS_ALACRITTY_TOML,
            RESTORE_ALACRITTY,
        )?;
    }

    if config.adapter_enabled("iterm2") {
        any_updated |= swap_iterm2_to_agent(platform, paths)?;
    }

    Ok(any_updated)
}

fn restore_all_terminals(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
) -> Result<bool> {
    let mut any_updated = false;

    if config.adapter_enabled("windows-terminal") {
        if let Some(payload) = load_wt_payload(platform, paths, config, artifact_names::WT_VISUAL)?
        {
            any_updated |= apply_wt_visual(platform, &payload)?;
        }
    }

    if restore_include_artifact(
        platform,
        paths,
        artifact_names::GHOSTTY_CONF,
        RESTORE_GHOSTTY,
    )? {
        let _ = ghostty::reload(platform);
        any_updated = true;
    }

    if restore_include_artifact(platform, paths, artifact_names::KITTY_CONF, RESTORE_KITTY)? {
        reload_kitty(platform);
        any_updated = true;
    }

    any_updated |= restore_include_artifact(
        platform,
        paths,
        artifact_names::WEZTERM_LUA,
        RESTORE_WEZTERM,
    )?;

    any_updated |= restore_include_artifact(
        platform,
        paths,
        artifact_names::ALACRITTY_TOML,
        RESTORE_ALACRITTY,
    )?;

    any_updated |= restore_iterm2(platform, paths)?;

    Ok(any_updated)
}

fn has_any_precompiled_agent_visual(platform: &dyn Platform, paths: &KisekiPaths) -> bool {
    [
        artifact_names::AGENTS_WT_VISUAL,
        artifact_names::AGENTS_GHOSTTY_CONF,
        artifact_names::AGENTS_KITTY_CONF,
        artifact_names::AGENTS_WEZTERM_LUA,
        artifact_names::AGENTS_ALACRITTY_TOML,
        artifact_names::AGENTS_ITERM2_VISUAL_JSON,
    ]
    .iter()
    .any(|rel| platform.exists(&paths.generated(rel)))
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Enters an interactive Coding Agent session, morphing the active terminal in
/// place to the pre-compiled Coding Agent visual artefacts.
pub fn enter_session(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
    state: &State,
    agent: &str,
    pid: u32,
    dry_run: bool,
) -> Result<SwitchOutcome> {
    let agent_theme = state.agent.effective_theme(&state.active_theme);
    if state.agent.mode != AgentSlotMode::Independent || agent_theme == &state.active_theme {
        return Ok(SwitchOutcome::NoOp {
            reason: "agent slot follows terminal theme",
        });
    }

    let _lock = if dry_run {
        None
    } else {
        Some(platform.acquire_lock(&paths.lock_file(), LOCK_TIMEOUT)?)
    };

    if !has_any_precompiled_agent_visual(platform, paths) {
        return Ok(SwitchOutcome::NoOp {
            reason: "missing pre-compiled generated/agents/* visual artefacts",
        });
    }

    let mut doc = load_sessions(platform, paths);
    doc.sessions
        .retain(|lease| lease.pid != pid && platform.process_alive(lease.pid));
    doc.sessions.push(AgentSessionLease {
        pid,
        agent: agent.to_string(),
        started_at: platform.now_rfc3339(),
    });
    let active_sessions = doc.sessions.len();
    let theme_id = agent_theme.as_str().to_string();

    let terminal_updated = if dry_run {
        false
    } else {
        save_sessions(platform, paths, &doc)?;
        apply_all_terminals_to_agent(platform, paths, config)?
    };

    Ok(SwitchOutcome::SwitchedToAgent {
        theme_id,
        active_sessions,
        terminal_updated,
    })
}

/// Leaves a Coding Agent session (or prunes dead PIDs), restoring the terminal
/// slot visuals once the last live session exits.
pub fn leave_session(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
    state: &State,
    pid: Option<u32>,
    dry_run: bool,
) -> Result<SwitchOutcome> {
    let sessions_file = paths.agent_sessions_file();
    if !platform.exists(&sessions_file) {
        return Ok(SwitchOutcome::NoOp {
            reason: "no active agent sessions",
        });
    }

    let _lock = if dry_run {
        None
    } else {
        Some(platform.acquire_lock(&paths.lock_file(), LOCK_TIMEOUT)?)
    };

    if !platform.exists(&sessions_file) {
        return Ok(SwitchOutcome::NoOp {
            reason: "no active agent sessions",
        });
    }

    let mut doc = load_sessions(platform, paths);
    let before = doc.sessions.len();
    doc.sessions.retain(|lease| {
        if let Some(target_pid) = pid {
            if lease.pid == target_pid {
                return false;
            }
        }
        platform.process_alive(lease.pid)
    });

    if !doc.sessions.is_empty() {
        let active_sessions = doc.sessions.len();
        if !dry_run && active_sessions != before {
            save_sessions(platform, paths, &doc)?;
        }
        return Ok(SwitchOutcome::KeptAgent { active_sessions });
    }

    if !dry_run {
        platform.remove_file(&sessions_file)?;
    }

    let theme_id = state.active_theme.as_str().to_string();
    let terminal_updated = if dry_run {
        false
    } else {
        restore_all_terminals(platform, paths, config)?
    };

    Ok(SwitchOutcome::RestoredTerminal {
        theme_id,
        terminal_updated,
    })
}

/// Called after an explicit terminal-slot transaction (`kiseki use`, `compose`, ...)
/// rewrote `generated/*`: the freshly compiled terminal artefacts are now the
/// source of truth, so any pre-switch backups are obsolete and must never be
/// restored over the new theme when the last Coding Agent session exits.
pub fn reset_after_terminal_apply(platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
    clear_restore_backups(platform, paths);
    prune_stale_leases_only(platform, paths)
}

/// Clears any stale (dead-PID) session leases and orphan restore backups
/// without touching live sessions.
pub fn prune_stale_leases_only(platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
    let sessions_file = paths.agent_sessions_file();
    if !platform.exists(&sessions_file) {
        clear_restore_backups(platform, paths);
        return Ok(());
    }
    let mut doc = load_sessions(platform, paths);
    let before = doc.sessions.len();
    doc.sessions.retain(|lease| platform.process_alive(lease.pid));
    if doc.sessions.is_empty() {
        platform.remove_file(&sessions_file)?;
        clear_restore_backups(platform, paths);
    } else if doc.sessions.len() != before {
        save_sessions(platform, paths, &doc)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_compiler::{compile, CompileInput, CompileOptions};
    use kiseki_platform::MockPlatform;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::{OsKind, RenderingProfile, ThemeId};

    fn load_pack(manifest: &str, tokens: &str) -> ThemePack {
        ThemePack {
            manifest: serde_json::from_str(manifest).unwrap(),
            tokens: serde_json::from_str(tokens).unwrap(),
        }
    }

    fn compile_kyoto_and_starlight(
        dir: &Path,
        platform: &MockPlatform,
        macos_scale: bool,
    ) -> kiseki_compiler::CompileOutput {
        let term_pack = load_pack(
            include_str!("../../../themes/kyoto-sakura/manifest.json"),
            include_str!("../../../themes/kyoto-sakura/tokens.json"),
        );
        let agent_pack = load_pack(
            include_str!("../../../themes/starlight-8bit/manifest.json"),
            include_str!("../../../themes/starlight-8bit/tokens.json"),
        );
        let term = ResolvedTheme::from_pack(&term_pack, RenderingProfile::Balanced);
        let agent = ResolvedTheme::from_pack(&agent_pack, RenderingProfile::Balanced);

        let term_root = dir.join("themes/kyoto-sakura");
        let agent_root = dir.join("themes/starlight-8bit");
        let opts = CompileOptions::new(platform.paths().config_dir(), &term_root)
            .with_macos_font_scale(macos_scale)
            .with_agent_theme_root(Some(agent_root))
            .with_agent_font_families(vec!["DepartureMono Nerd Font".to_string()])
            .with_font_families(vec!["Maple Mono NF CN".to_string()]);
        let out = compile(
            &CompileInput::new(&term, opts)
                .with_agent_theme(Some(&agent))
                .with_glsl(Some(include_str!(
                    "../../../themes/kyoto-sakura/shaders/live.glsl"
                )))
                .with_hlsl(Some(include_str!(
                    "../../../themes/kyoto-sakura/shaders/live.hlsl"
                )))
                .with_agent_glsl(Some(include_str!(
                    "../../../themes/starlight-8bit/shaders/live.glsl"
                )))
                .with_agent_hlsl(Some(include_str!(
                    "../../../themes/starlight-8bit/shaders/live.hlsl"
                )))
                .with_agent_logo(Some(include_str!(
                    "../../../themes/starlight-8bit/assets/logo.txt"
                ))),
        )
        .unwrap();

        for (rel, content) in out.artifacts.iter() {
            let dest = platform.paths().generated(rel.as_str());
            if let Some(parent) = dest.parent() {
                platform.create_dir_all(parent).unwrap();
            }
            platform
                .write_preserving_symlinks(&dest, content.as_bytes())
                .unwrap();
        }
        out
    }

    fn setup_fixture() -> (tempfile::TempDir, MockPlatform, State, Config, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::Windows);
        let wt_settings = dir.path().join("wt-settings.json");
        platform.set_env("KISEKI_WT_SETTINGS", &wt_settings.to_string_lossy());
        platform
            .write_preserving_symlinks(
                &wt_settings,
                br#"{
  // user comment preserved
  "profiles": { "defaults": {}, "list": [] },
  "schemes": []
}
"#,
            )
            .unwrap();

        let out = compile_kyoto_and_starlight(dir.path(), &platform, false);

        // Start WT on kyoto-sakura
        let term_payload =
            WtVisualPayload::from_json(out.artifacts.get(artifact_names::WT_VISUAL).unwrap())
                .unwrap();
        apply_wt_visual(&platform, &term_payload).unwrap();

        let mut state = State::new(
            ThemeId::new("kyoto-sakura").unwrap(),
            "2026-11-29T00:00:00Z",
        );
        state
            .agent
            .set_independent(ThemeId::new("starlight-8bit").unwrap());
        let config = Config::default();

        (dir, platform, state, config, wt_settings)
    }

    #[test]
    fn enter_and_leave_refcounts_concurrent_tabs_and_prunes_dead_pids() {
        let (_dir, platform, state, config, wt_settings) = setup_fixture();
        let paths = platform.paths().clone();
        platform.set_pid_alive(1001, true);
        platform.set_pid_alive(1002, true);

        // Initially on Kyoto Sakura
        let raw0 = platform.read_to_string(&wt_settings).unwrap().unwrap();
        assert!(raw0.contains("Kiseki: Kyoto Sakura"));
        assert!(raw0.contains("// user comment preserved"));

        // Tab 1 enters pi -> morphs to Starlight 8-Bit (font + shader + wallpaper + scheme)
        let r1 = enter_session(&platform, &paths, &config, &state, "pi", 1001, false).unwrap();
        assert_eq!(
            r1,
            SwitchOutcome::SwitchedToAgent {
                theme_id: "starlight-8bit".to_string(),
                active_sessions: 1,
                terminal_updated: true,
            }
        );
        let raw1 = platform.read_to_string(&wt_settings).unwrap().unwrap();
        assert!(raw1.contains("Kiseki: Starlight 8-Bit"), "{raw1}");
        assert!(raw1.contains("DepartureMono Nerd Font"), "{raw1}");
        assert!(raw1.contains("active.hlsl"), "{raw1}");
        assert!(raw1.contains("starlight-8bit"), "{raw1}");
        assert!(raw1.contains("// user comment preserved"));

        // Tab 2 enters pi -> idempotent (no duplicate write / flicker), count = 2
        let r2 = enter_session(&platform, &paths, &config, &state, "pi", 1002, false).unwrap();
        assert_eq!(
            r2,
            SwitchOutcome::SwitchedToAgent {
                theme_id: "starlight-8bit".to_string(),
                active_sessions: 2,
                terminal_updated: false,
            }
        );

        // Tab 1 exits -> Tab 2 still alive, stays on Starlight 8-Bit
        let r3 = leave_session(&platform, &paths, &config, &state, Some(1001), false).unwrap();
        assert_eq!(r3, SwitchOutcome::KeptAgent { active_sessions: 1 });
        assert!(platform
            .read_to_string(&wt_settings)
            .unwrap()
            .unwrap()
            .contains("Kiseki: Starlight 8-Bit"));

        // Tab 2 crashes (PID dies) -> prune restores Kyoto Sakura and removes lease file!
        platform.set_pid_alive(1002, false);
        let r4 = leave_session(&platform, &paths, &config, &state, None, false).unwrap();
        assert_eq!(
            r4,
            SwitchOutcome::RestoredTerminal {
                theme_id: "kyoto-sakura".to_string(),
                terminal_updated: true,
            }
        );
        assert!(!platform.exists(&paths.agent_sessions_file()));
        let raw_end = platform.read_to_string(&wt_settings).unwrap().unwrap();
        assert!(raw_end.contains("Kiseki: Kyoto Sakura"), "{raw_end}");
        assert!(raw_end.contains("Maple Mono NF CN"), "{raw_end}");
        assert!(raw_end.contains("// user comment preserved"));
    }

    #[test]
    fn macos_ghostty_kitty_wezterm_alacritty_and_iterm2_switch_and_restore_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::MacOs);
        let paths = platform.paths().clone();

        let ghostty_cfg = dir.path().join("ghostty/config");
        let kitty_cfg = dir.path().join("kitty/kitty.conf");
        let wezterm_cfg = dir.path().join("wezterm.lua");
        let alacritty_cfg = dir.path().join("alacritty.toml");
        let iterm2_profile = dir.path().join("iTerm2/DynamicProfiles/kiseki-terminal.json");
        for p in [&ghostty_cfg, &kitty_cfg, &wezterm_cfg, &alacritty_cfg] {
            platform.create_dir_all(p.parent().unwrap()).unwrap();
            platform.write_preserving_symlinks(p, b"# host\n").unwrap();
        }
        platform.set_env("KISEKI_GHOSTTY_CONFIG", &ghostty_cfg.to_string_lossy());
        platform.set_env("KISEKI_KITTY_CONFIG", &kitty_cfg.to_string_lossy());
        platform.set_env("KISEKI_WEZTERM_CONFIG", &wezterm_cfg.to_string_lossy());
        platform.set_env("KISEKI_ALACRITTY_CONFIG", &alacritty_cfg.to_string_lossy());
        platform.set_env(
            "KISEKI_ITERM2_DYNAMIC_PROFILE",
            &iterm2_profile.to_string_lossy(),
        );

        let out = compile_kyoto_and_starlight(dir.path(), &platform, true);

        // Seed iTerm2 dynamic profile with user parent profile inheritance
        let iterm_init = kiseki_compiler::iterm2::with_parent_name(
            out.artifacts
                .get(artifact_names::ITERM2_DYNAMIC_PROFILE)
                .unwrap(),
            "MyCustomParent",
        )
        .unwrap();
        platform.create_dir_all(iterm2_profile.parent().unwrap()).unwrap();
        platform
            .write_preserving_symlinks(&iterm2_profile, iterm_init.as_bytes())
            .unwrap();

        let mut state = State::new(
            ThemeId::new("kyoto-sakura").unwrap(),
            "2026-11-29T00:00:00Z",
        );
        state
            .agent
            .set_independent(ThemeId::new("starlight-8bit").unwrap());
        let config = Config::default();

        platform.set_pid_alive(3001, true);
        platform.set_pid_alive(3002, true);

        // Enter Tab 1 -> swaps all 5 macOS terminals to Starlight 8-Bit
        let entered = enter_session(&platform, &paths, &config, &state, "pi", 3001, false).unwrap();
        assert_eq!(
            entered,
            SwitchOutcome::SwitchedToAgent {
                theme_id: "starlight-8bit".to_string(),
                active_sessions: 1,
                terminal_updated: true,
            }
        );

        let ghostty_during = platform
            .read_to_string(&paths.generated(artifact_names::GHOSTTY_CONF))
            .unwrap()
            .unwrap();
        assert!(ghostty_during.contains("DepartureMono Nerd Font"), "{ghostty_during}");
        assert!(ghostty_during.contains("agents/active.glsl") || ghostty_during.contains("agents\\active.glsl"), "{ghostty_during}");
        assert!(ghostty_during.contains("starlight-8bit"), "{ghostty_during}");

        let kitty_during = platform
            .read_to_string(&paths.generated(artifact_names::KITTY_CONF))
            .unwrap()
            .unwrap();
        assert!(kitty_during.contains("starlight-8bit"), "{kitty_during}");

        let wezterm_during = platform
            .read_to_string(&paths.generated(artifact_names::WEZTERM_LUA))
            .unwrap()
            .unwrap();
        assert!(wezterm_during.contains("starlight-8bit"), "{wezterm_during}");

        let alacritty_during = platform
            .read_to_string(&paths.generated(artifact_names::ALACRITTY_TOML))
            .unwrap()
            .unwrap();
        assert!(alacritty_during.contains("starlight-8bit"), "{alacritty_during}");

        let iterm_during = platform.read_to_string(&iterm2_profile).unwrap().unwrap();
        assert!(iterm_during.contains("starlight-8bit"), "{iterm_during}");
        assert!(
            iterm_during.contains("\"Dynamic Profile Parent Name\": \"MyCustomParent\""),
            "iTerm2 parent inheritance must survive in-place switch:\n{iterm_during}"
        );

        // Tab 2 enters -> must NOT clobber Kyoto Sakura restore backups, and no duplicate writes!
        let entered2 = enter_session(&platform, &paths, &config, &state, "pi", 3002, false).unwrap();
        assert_eq!(
            entered2,
            SwitchOutcome::SwitchedToAgent {
                theme_id: "starlight-8bit".to_string(),
                active_sessions: 2,
                terminal_updated: false,
            }
        );

        // Leave Tab 1 -> stays on Starlight 8-Bit
        let left1 = leave_session(&platform, &paths, &config, &state, Some(3001), false).unwrap();
        assert_eq!(left1, SwitchOutcome::KeptAgent { active_sessions: 1 });

        // Leave Tab 2 -> restores Kyoto Sakura across all 5 macOS terminals and clears backups!
        let left2 = leave_session(&platform, &paths, &config, &state, Some(3002), false).unwrap();
        assert_eq!(
            left2,
            SwitchOutcome::RestoredTerminal {
                theme_id: "kyoto-sakura".to_string(),
                terminal_updated: true,
            }
        );

        let ghostty_after = platform
            .read_to_string(&paths.generated(artifact_names::GHOSTTY_CONF))
            .unwrap()
            .unwrap();
        assert!(ghostty_after.contains("Maple Mono NF CN"), "{ghostty_after}");
        assert!(ghostty_after.contains("kyoto-sakura"), "{ghostty_after}");
        assert!(ghostty_after.contains("shaders/active.glsl") || ghostty_after.contains("shaders\\active.glsl"), "{ghostty_after}");

        let iterm_after = platform.read_to_string(&iterm2_profile).unwrap().unwrap();
        assert!(iterm_after.contains("kyoto-sakura"), "{iterm_after}");
        assert!(iterm_after.contains("\"Dynamic Profile Parent Name\": \"MyCustomParent\""));

        assert!(!platform.exists(&paths.agent_sessions_file()));
        assert!(!platform.exists(&paths.agent_switch_restore_dir().join(RESTORE_GHOSTTY)));
        assert!(!platform.exists(&paths.agent_switch_restore_dir().join(RESTORE_ITERM2)));
    }

    #[test]
    fn follow_mode_enter_is_noop() {
        let (_dir, platform, mut state, config, _wt_settings) = setup_fixture();
        state.agent.set_follow();
        let outcome =
            enter_session(&platform, platform.paths(), &config, &state, "pi", 2001, false).unwrap();
        assert_eq!(
            outcome,
            SwitchOutcome::NoOp {
                reason: "agent slot follows terminal theme",
            }
        );
        assert!(!platform.exists(&platform.paths().agent_sessions_file()));
    }
}
