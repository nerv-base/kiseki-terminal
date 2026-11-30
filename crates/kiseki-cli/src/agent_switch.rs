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

use kiseki_adapters::windows_terminal::{resolve_wt_settings, uses_default_scheme};
use kiseki_adapters::{WindowsTerminalAdapter, WtBaseline};
use kiseki_compiler::{
    artifact_names, iterm2::DynamicProfile, WtAgentProfilePayload, WtVisualPayload,
};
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
    /// `None` identifies a session created before per-channel tracking was available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_terminal_settings: Option<Vec<PathBuf>>,
    /// Newly recorded channels can coexist with an outstanding pre-upgrade restore.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    legacy_windows_terminal_pending: bool,
}

fn default_schema_version() -> u32 {
    SESSIONS_SCHEMA_VERSION
}

impl Default for AgentSessionsFile {
    fn default() -> Self {
        Self {
            schema_version: SESSIONS_SCHEMA_VERSION,
            sessions: Vec::new(),
            windows_terminal_settings: Some(Vec::new()),
            legacy_windows_terminal_pending: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchOutcome {
    NoOp {
        reason: &'static str,
    },
    SwitchedToAgent {
        theme_id: String,
        active_sessions: usize,
        terminal_updated: bool,
    },
    KeptAgent {
        active_sessions: usize,
    },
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
pub fn active_live_sessions(
    platform: &dyn Platform,
    paths: &KisekiPaths,
) -> Vec<AgentSessionLease> {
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
    let target = paths.agent_sessions_file();
    let outcome = platform.write_preserving_symlinks_with_sync(
        &target,
        format!("{encoded}\n").as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    if !outcome.is_written() {
        return Err(KisekiError::State(format!(
            "cannot save Agent sessions at {}",
            target.display()
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Terminal detection helpers (fast, zero-fork)
// ---------------------------------------------------------------------------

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
    if platform.env_var("ALACRITTY_WINDOW_ID").is_some()
        || platform.env_var("ALACRITTY_SOCKET").is_some()
        || platform.env_var("ALACRITTY_LOG").is_some()
        || platform.env_var("TERM").is_some_and(|term| {
            term.eq_ignore_ascii_case("alacritty") || term.starts_with("alacritty-")
        })
    {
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

fn apply_wt_visual(
    platform: &dyn Platform,
    settings_path: &Path,
    payload: &WtVisualPayload,
) -> Result<bool> {
    let Some(original) = platform.read_to_string(settings_path)? else {
        return Ok(false);
    };
    let patched = kiseki_adapters::patch_settings(&original, payload)?;
    if patched == original {
        return Ok(false);
    }
    let baseline = kiseki_adapters::WindowsTerminalAdapter::baseline_path(platform.paths());
    kiseki_adapters::WindowsTerminalAdapter::ensure_baseline(
        platform,
        &baseline,
        settings_path,
        &original,
    )?;
    let outcome = platform.write_preserving_symlinks_with_sync(
        settings_path,
        patched.as_bytes(),
        SyncMode::AtomicNoSync,
    )?;
    if !outcome.is_written() {
        return Err(KisekiError::State(format!(
            "cannot update Windows Terminal settings at {}",
            settings_path.display()
        )));
    }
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
    let Some(bytes) = platform.read_bytes(&profile_path)? else {
        return Ok(false);
    };
    if !DynamicProfile::Active.owns(&bytes)
        || !kiseki_tx::iterm2::recorded(platform, &profile_path, &bytes)?
    {
        return Ok(false);
    }
    let current = std::str::from_utf8(&bytes).expect("a parsed JSON profile is UTF-8");
    let Some(agent_raw) =
        platform.read_to_string(&paths.generated(artifact_names::AGENTS_ITERM2_VISUAL_JSON))?
    else {
        return Ok(false);
    };

    if !DynamicProfile::Active.owns(agent_raw.as_bytes()) {
        return Ok(false);
    }
    let restore_dir = paths.agent_switch_restore_dir();
    let backup_path = restore_dir.join(RESTORE_ITERM2);
    if platform.read_bytes(&backup_path)?.is_none() {
        platform.create_dir_all(&restore_dir)?;
        kiseki_tx::iterm2::replace(platform, &backup_path, None, &bytes, true)?;
    }

    let target_content = match extract_iterm2_parent_name(current) {
        Some(parent) => kiseki_compiler::iterm2::with_parent_name(&agent_raw, &parent)?,
        None => agent_raw,
    };
    if current == target_content {
        return Ok(false);
    }
    kiseki_tx::iterm2::replace(
        platform,
        &profile_path,
        Some(&bytes),
        target_content.as_bytes(),
        true,
    )?;
    Ok(true)
}

fn restore_iterm2(platform: &dyn Platform, paths: &KisekiPaths) -> Result<bool> {
    let backup_path = paths.agent_switch_restore_dir().join(RESTORE_ITERM2);
    let Some(backup_content) = platform.read_bytes(&backup_path)? else {
        return Ok(false);
    };
    let Some(profile_path) = iterm2_profile_path(platform) else {
        return Ok(false);
    };
    let current = platform.read_bytes(&profile_path)?;
    let backup_is_managed = DynamicProfile::Active.owns(&backup_content)
        && (kiseki_tx::iterm2::recorded(platform, &backup_path, &backup_content)?
            || kiseki_tx::iterm2::recorded(platform, &profile_path, &backup_content)?);
    let mut owned = false;
    if let Some(bytes) = current
        .as_deref()
        .filter(|bytes| DynamicProfile::Active.owns(bytes))
    {
        owned = kiseki_tx::iterm2::recorded(platform, &profile_path, bytes)?;
        if !owned {
            // Pre-upgrade enter had no receipt. Compare its actual Agent payload,
            // including the parent it inherited when this backup was taken.
            if let Some(mut agent) = platform
                .read_to_string(&paths.generated(artifact_names::AGENTS_ITERM2_VISUAL_JSON))?
            {
                if let Some(parent) = std::str::from_utf8(&backup_content)
                    .ok()
                    .and_then(extract_iterm2_parent_name)
                {
                    agent = kiseki_compiler::iterm2::with_parent_name(&agent, &parent)?;
                }
                owned = bytes == agent.as_bytes();
            }
        }
    }
    if !owned {
        // The user removed or replaced the drop-in. A pre-upgrade backup may
        // hold the only known copy of a personal profile.
        if backup_is_managed {
            platform.remove_file(&backup_path)?;
        }
        return Ok(false);
    }
    let changed = current.as_deref() != Some(backup_content.as_slice());
    if changed {
        kiseki_tx::iterm2::replace(
            platform,
            &profile_path,
            current.as_deref(),
            &backup_content,
            backup_is_managed,
        )?;
    }
    platform.remove_file(&backup_path)?;
    Ok(changed)
}

fn apply_all_terminals_to_agent(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
    wt_path: Option<&Path>,
) -> Result<bool> {
    let mut any_updated = false;

    if let Some(path) = wt_path {
        if let Some(payload) =
            load_wt_payload(platform, paths, config, artifact_names::AGENTS_WT_VISUAL)?
        {
            any_updated |= apply_wt_visual(platform, path, &payload)?;
        }
    }

    if config.adapter_enabled("ghostty")
        && ghostty_active(platform)
        && swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::GHOSTTY_CONF,
            artifact_names::AGENTS_GHOSTTY_CONF,
            RESTORE_GHOSTTY,
        )?
    {
        let _ = ghostty::reload(platform);
        any_updated = true;
    }

    if config.adapter_enabled("kitty")
        && kitty_active(platform)
        && swap_include_artifact_to_agent(
            platform,
            paths,
            artifact_names::KITTY_CONF,
            artifact_names::AGENTS_KITTY_CONF,
            RESTORE_KITTY,
        )?
    {
        reload_kitty(platform);
        any_updated = true;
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
    wt_paths: &[PathBuf],
) -> Result<bool> {
    let mut any_updated = false;

    if !wt_paths.is_empty() {
        if let Some(payload) = load_wt_payload(platform, paths, config, artifact_names::WT_VISUAL)?
        {
            for path in wt_paths {
                any_updated |= apply_wt_visual(platform, path, &payload)?;
            }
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

/// Recover pre-upgrade channels before a new write can make another host look like
/// an old Agent host. A final leave may also name the missing channel explicitly.
fn recover_legacy_wt_channels(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    config: &Config,
    doc: &mut AgentSessionsFile,
    final_leave: bool,
) -> Result<()> {
    let known = doc.windows_terminal_settings.get_or_insert_default();
    let baseline = WindowsTerminalAdapter::baseline_path(paths);
    let explicit = platform
        .env_var("KISEKI_WT_SETTINGS")
        .filter(|v| !v.is_empty());
    if platform.os() != OsKind::Windows
        && known.is_empty()
        && explicit.is_none()
        && !platform.exists(&baseline)
    {
        doc.legacy_windows_terminal_pending = false;
        return Ok(());
    }

    let explicit = explicit
        .and_then(|path| std::fs::canonicalize(path).ok())
        .filter(|path| path.is_file() && !known.contains(path));
    let mut recovered = Vec::new();
    if let Some(agent) = load_wt_payload(platform, paths, config, artifact_names::AGENTS_WT_VISUAL)?
    {
        let mut candidates = Vec::new();
        for entry in WtBaseline::load_all(&baseline, platform)? {
            if let Ok(source) = std::fs::canonicalize(entry.source) {
                candidates.push(source);
            }
        }
        // A pre-upgrade Agent could be the first WT writer and leave no baseline.
        // An explicitly selected host already showing Agent colors before enter is evidence too.
        candidates.extend(explicit.iter().cloned());
        candidates.sort_unstable();
        candidates.dedup();
        for source in candidates {
            if known.contains(&source) {
                continue;
            }
            let Ok(Some(current)) = platform.read_to_string(&source) else {
                continue;
            };
            if uses_default_scheme(&current, agent.scheme_name()).unwrap_or(false) {
                recovered.push(source);
            }
        }
    }
    if recovered.is_empty() && final_leave {
        let path = explicit.ok_or_else(|| KisekiError::State(
            "cannot identify the pre-upgrade Agent channel; set KISEKI_WT_SETTINGS to its settings.json and retry `kiseki agent leave`".to_owned(),
        ))?;
        recovered.push(path);
    }
    if !recovered.is_empty() {
        known.extend(recovered);
        doc.legacy_windows_terminal_pending = false;
    }
    Ok(())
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
    doc.legacy_windows_terminal_pending |=
        doc.windows_terminal_settings.is_none() && !doc.sessions.is_empty();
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
        let wt_path = if config.adapter_enabled("windows-terminal")
            && platform.exists(&paths.generated(artifact_names::AGENTS_WT_VISUAL))
        {
            resolve_wt_settings(platform)
                .map_err(|hint| KisekiError::adapter("windows-terminal", hint))?
                .filter(|path| {
                    matches!(
                        platform.inspect(path),
                        PathKind::Regular | PathKind::WritableSymlink(_)
                    )
                })
                .and_then(|path| std::fs::canonicalize(path).ok())
        } else {
            None
        };
        if doc.legacy_windows_terminal_pending {
            recover_legacy_wt_channels(platform, paths, config, &mut doc, false)?;
        }
        let touched = doc.windows_terminal_settings.get_or_insert_with(Vec::new);
        if let Some(path) = &wt_path {
            if !touched.contains(path) {
                touched.push(path.clone());
            }
        }
        save_sessions(platform, paths, &doc)?;
        apply_all_terminals_to_agent(platform, paths, config, wt_path.as_deref())?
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
    let legacy_pending = doc.legacy_windows_terminal_pending
        || (doc.windows_terminal_settings.is_none() && before > 0);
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

    let theme_id = state.active_theme.as_str().to_string();
    let terminal_updated = if dry_run {
        false
    } else {
        if legacy_pending {
            recover_legacy_wt_channels(platform, paths, config, &mut doc, true)?;
            // Persist the old channel identities before restoring any. If another
            // host fails later, a retry can no longer identify them by Agent colors.
            save_sessions(platform, paths, &doc)?;
        }
        let channels = doc.windows_terminal_settings.as_deref().unwrap_or_default();
        let updated = restore_all_terminals(platform, paths, config, channels)?;
        platform.remove_file(&sessions_file)?;
        updated
    };

    Ok(SwitchOutcome::RestoredTerminal {
        theme_id,
        terminal_updated,
    })
}

/// A terminal transaction replaces the live generated includes, even if
/// `--only` excluded their adapters. iTerm2's live file is a separate copy:
/// rebase its pending restore on the new terminal slot. Leave and prune can
/// then restore it after the last lease, including a crashed session.
pub(crate) fn reset_after_terminal_apply(
    platform: &dyn Platform,
    paths: &KisekiPaths,
) -> Result<()> {
    let dir = paths.agent_switch_restore_dir();
    for name in [
        RESTORE_GHOSTTY,
        RESTORE_KITTY,
        RESTORE_WEZTERM,
        RESTORE_ALACRITTY,
    ] {
        platform.remove_file(&dir.join(name))?;
    }
    let backup_path = dir.join(RESTORE_ITERM2);
    let Some(backup) = platform.read_bytes(&backup_path)? else {
        return Ok(());
    };
    // A backup taken by an older client could be the only copy of personal edits.
    let Some(host) = iterm2_profile_path(platform) else {
        return Ok(());
    };
    if !DynamicProfile::Active.owns(&backup)
        || !(kiseki_tx::iterm2::recorded(platform, &backup_path, &backup)?
            || kiseki_tx::iterm2::recorded(platform, &host, &backup)?)
    {
        return Ok(());
    }
    let latest =
        platform.read_to_string(&paths.generated(artifact_names::ITERM2_DYNAMIC_PROFILE))?;
    if let Some(mut latest) = latest.filter(|s| DynamicProfile::Active.owns(s.as_bytes())) {
        if let Some(parent) = std::str::from_utf8(&backup)
            .ok()
            .and_then(extract_iterm2_parent_name)
        {
            if extract_iterm2_parent_name(&latest).is_none() {
                latest = kiseki_compiler::iterm2::with_parent_name(&latest, &parent)?;
            }
        }
        if latest.as_bytes() != backup {
            kiseki_tx::iterm2::replace(
                platform,
                &backup_path,
                Some(&backup),
                latest.as_bytes(),
                true,
            )?;
        }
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
        apply_wt_visual(&platform, &wt_settings, &term_payload).unwrap();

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
    fn last_agent_exit_restores_only_the_windows_terminal_channels_that_entered() {
        let (dir, platform, state, config, stable) = setup_fixture();
        let preview = dir.path().join("preview.json");
        let unrelated = dir.path().join("unrelated.json");
        for path in [&preview, &unrelated] {
            platform.write_preserving_symlinks(path, b"{}").unwrap();
        }
        let preview_settings = dir.path().join("preview-config");
        platform.create_dir_all(&preview_settings).unwrap();
        let preview_alias = preview_settings.join("..").join("preview.json");
        for (pid, path) in [(1001, &stable), (1002, &preview_alias)] {
            platform.set_pid_alive(pid, true);
            platform.set_env("KISEKI_WT_SETTINGS", path.to_str().unwrap());
            enter_session(
                &platform,
                platform.paths(),
                &config,
                &state,
                "pi",
                pid,
                false,
            )
            .unwrap();
        }
        let leases = load_sessions(&platform, platform.paths());
        let touched = leases.windows_terminal_settings.unwrap();
        assert!(touched.contains(&std::fs::canonicalize(&preview).unwrap()));
        platform.set_env("KISEKI_WT_SETTINGS", unrelated.to_str().unwrap());
        platform.set_pid_alive(1001, false);
        leave_session(
            &platform,
            platform.paths(),
            &config,
            &state,
            Some(1002),
            false,
        )
        .unwrap();
        for path in [stable, preview] {
            let settings = platform.read_to_string(&path).unwrap().unwrap();
            assert!(
                settings.contains("Kiseki: Kyoto Sakura"),
                "{} was not restored",
                path.display()
            );
        }
        assert_eq!(platform.read_to_string(&unrelated).unwrap().unwrap(), "{}");
    }

    #[test]
    fn unknown_wt_session_reports_the_settings_hint_before_touching_hosts() {
        let (_dir, platform, state, config, settings) = setup_fixture();
        platform
            .set_env("KISEKI_WT_SETTINGS", "")
            .set_env("WT_SESSION", "unknown-channel");
        let original = std::fs::read(&settings).unwrap();
        let error = enter_session(
            &platform,
            platform.paths(),
            &config,
            &state,
            "pi",
            1001,
            false,
        )
        .unwrap_err();
        assert!(error.to_string().contains("KISEKI_WT_SETTINGS"));
        assert_eq!(std::fs::read(settings).unwrap(), original);
        assert!(!platform.exists(&platform.paths().agent_sessions_file()));
    }

    #[test]
    fn enter_with_no_wt_records_an_empty_channel_list_after_an_empty_legacy_file() {
        let (_dir, platform, state, mut config, _) = setup_fixture();
        config.enabled_adapters = Some(vec!["wezterm".into()]);
        platform.set_env("KISEKI_WT_SETTINGS", "");
        let paths = platform.paths();
        platform
            .write_preserving_symlinks(&paths.agent_sessions_file(), br#"{"sessions":[]}"#)
            .unwrap();
        enter_session(&platform, paths, &config, &state, "pi", 1001, false).unwrap();
        let doc = load_sessions(&platform, paths);
        assert_eq!(
            doc.windows_terminal_settings.as_deref(),
            Some([].as_slice())
        );
        assert!(!doc.legacy_windows_terminal_pending);
        leave_session(&platform, paths, &config, &state, Some(1001), false).unwrap();
        assert!(!platform.exists(&paths.agent_sessions_file()));
    }

    #[test]
    fn read_only_channel_keeps_last_lease_for_retry() {
        let (_dir, platform, state, config, settings) = setup_fixture();
        let paths = platform.paths();
        platform.set_pid_alive(1001, true);
        enter_session(&platform, paths, &config, &state, "pi", 1001, false).unwrap();
        let writable = std::fs::metadata(&settings).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&settings, read_only).unwrap();
        assert!(leave_session(&platform, paths, &config, &state, Some(1001), false).is_err());
        assert!(platform.exists(&paths.agent_sessions_file()));
        std::fs::set_permissions(&settings, writable).unwrap();
        leave_session(&platform, paths, &config, &state, Some(1001), false).unwrap();
        assert!(!platform.exists(&paths.agent_sessions_file()));
        assert!(platform
            .read_to_string(&settings)
            .unwrap()
            .unwrap()
            .contains("Kiseki: Kyoto Sakura"));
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
    fn iterm2_agent_switch_preserves_personal_takeovers_and_pre_upgrade_backups() {
        let (dir, platform, _, _, _) = setup_fixture();
        let paths = platform.paths();
        let host = dir.path().join("kiseki-terminal.json");
        platform.set_env("KISEKI_ITERM2_DYNAMIC_PROFILE", host.to_str().unwrap());
        let backup = paths.agent_switch_restore_dir().join(RESTORE_ITERM2);
        let managed = platform
            .read_bytes(&paths.generated(artifact_names::ITERM2_DYNAMIC_PROFILE))
            .unwrap()
            .unwrap();
        let personal = br#"{"Profiles":[{"Name":"Work","Command":"build"}]}"#;
        platform.write_preserving_symlinks(&host, personal).unwrap();
        assert!(!swap_iterm2_to_agent(&platform, paths).unwrap());
        assert!(!platform.exists(&backup));
        assert_eq!(platform.read_bytes(&host).unwrap().unwrap(), personal);

        let mut edited: serde_json::Value = serde_json::from_slice(&managed).unwrap();
        edited["Profiles"][0]["Normal Font"] = serde_json::json!("Personal-Regular 37");
        let edited = serde_json::to_vec(&edited).unwrap();
        for takeover in [Some(personal.as_slice()), Some(edited.as_slice()), None] {
            kiseki_tx::iterm2::replace(&platform, &host, None, &managed, true).unwrap();
            assert!(swap_iterm2_to_agent(&platform, paths).unwrap());
            if let Some(bytes) = takeover {
                platform.write_preserving_symlinks(&host, bytes).unwrap();
            } else {
                platform.remove_file(&host).unwrap();
            }
            assert!(!restore_iterm2(&platform, paths).unwrap());
            assert_eq!(platform.read_bytes(&host).unwrap().as_deref(), takeover);
            assert!(!platform.exists(&backup));
        }

        // A pre-upgrade switch could have taken the only copy of a personal file.
        platform
            .write_preserving_symlinks(&backup, personal)
            .unwrap();
        reset_after_terminal_apply(&platform, paths).unwrap();
        assert!(!restore_iterm2(&platform, paths).unwrap());
        assert_eq!(platform.read_bytes(&backup).unwrap().unwrap(), personal);
        kiseki_tx::iterm2::replace(&platform, &host, None, &managed, true).unwrap();
        assert!(restore_iterm2(&platform, paths).unwrap());
        assert_eq!(platform.read_bytes(&host).unwrap().unwrap(), personal);
        assert!(!platform.exists(&backup));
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
        let iterm2_profile = dir
            .path()
            .join("iTerm2/DynamicProfiles/kiseki-terminal.json");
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
        platform
            .create_dir_all(iterm2_profile.parent().unwrap())
            .unwrap();
        kiseki_tx::iterm2::replace(
            &platform,
            &iterm2_profile,
            None,
            iterm_init.as_bytes(),
            true,
        )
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
        assert!(
            ghostty_during.contains("DepartureMono Nerd Font"),
            "{ghostty_during}"
        );
        assert!(
            ghostty_during.contains("agents/active.glsl")
                || ghostty_during.contains("agents\\active.glsl"),
            "{ghostty_during}"
        );
        assert!(
            ghostty_during.contains("starlight-8bit"),
            "{ghostty_during}"
        );

        let kitty_during = platform
            .read_to_string(&paths.generated(artifact_names::KITTY_CONF))
            .unwrap()
            .unwrap();
        assert!(kitty_during.contains("starlight-8bit"), "{kitty_during}");

        let wezterm_during = platform
            .read_to_string(&paths.generated(artifact_names::WEZTERM_LUA))
            .unwrap()
            .unwrap();
        assert!(
            wezterm_during.contains("starlight-8bit"),
            "{wezterm_during}"
        );

        let alacritty_during = platform
            .read_to_string(&paths.generated(artifact_names::ALACRITTY_TOML))
            .unwrap()
            .unwrap();
        assert!(
            alacritty_during.contains("starlight-8bit"),
            "{alacritty_during}"
        );

        let iterm_during = platform.read_to_string(&iterm2_profile).unwrap().unwrap();
        assert!(iterm_during.contains("starlight-8bit"), "{iterm_during}");
        assert!(
            iterm_during.contains("\"Dynamic Profile Parent Name\": \"MyCustomParent\""),
            "iTerm2 parent inheritance must survive in-place switch:\n{iterm_during}"
        );

        // Tab 2 enters -> must NOT clobber Kyoto Sakura restore backups, and no duplicate writes!
        let entered2 =
            enter_session(&platform, &paths, &config, &state, "pi", 3002, false).unwrap();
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
        assert!(
            ghostty_after.contains("Maple Mono NF CN"),
            "{ghostty_after}"
        );
        assert!(ghostty_after.contains("kyoto-sakura"), "{ghostty_after}");
        assert!(
            ghostty_after.contains("shaders/active.glsl")
                || ghostty_after.contains("shaders\\active.glsl"),
            "{ghostty_after}"
        );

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
        let outcome = enter_session(
            &platform,
            platform.paths(),
            &config,
            &state,
            "pi",
            2001,
            false,
        )
        .unwrap();
        assert_eq!(
            outcome,
            SwitchOutcome::NoOp {
                reason: "agent slot follows terminal theme",
            }
        );
        assert!(!platform.exists(&platform.paths().agent_sessions_file()));
    }
}
