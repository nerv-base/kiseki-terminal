//! Persistent configuration, active state and crash-safe preview recovery.
//!
//! Three files matter:
//! * `config.toml` — long-lived user preferences (prompt policy, aliases, ...);
//! * `state.json` — the active theme, composition, rendering profile and the
//!   monotonic generation counter;
//! * `state.gen` — a single integer shell hooks read on every prompt.
//!
//! `state.json` and `state.gen` are always written atomically and in that
//! order, so a crash between them can only ever leave the shell one generation
//! behind, never reading a half-written JSON document.

use std::path::{Path, PathBuf};

use kiseki_platform::{KisekiPaths, Platform, SyncMode, WriteOutcome};
use kiseki_types::{
    AgentSurfaceMode, Durability, KisekiError, LangPreference, PromptPolicy, PromptToolchainConfig,
    RenderingProfile, Result, ThemeId,
};
use serde::{Deserialize, Serialize};

/// Schema version of `state.json` and `config.toml`.
pub const STATE_SCHEMA_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// state.json
// ---------------------------------------------------------------------------

/// How the active theme is chosen when the system appearance changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    /// The user picked a theme explicitly; never follow the OS.
    #[default]
    Manual,
    /// Follow the system appearance using `pairing`.
    Auto,
}

/// Optional light/dark companion themes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pairing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ThemeId>,
}

/// Per-layer composition overrides (`kiseki compose`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositionState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atmosphere: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typography: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<ThemeId>,
}

impl CompositionState {
    pub fn is_empty(&self) -> bool {
        self.palette.is_none()
            && self.syntax.is_none()
            && self.atmosphere.is_none()
            && self.typography.is_none()
            && self.overrides.is_none()
    }

    /// Referenced themes in a stable order.
    pub fn referenced(&self) -> Vec<&ThemeId> {
        [
            self.palette.as_ref(),
            self.syntax.as_ref(),
            self.atmosphere.as_ref(),
            self.typography.as_ref(),
            self.overrides.as_ref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Rendering-related state.
///
/// Intentionally omits `deny_unknown_fields` so legacy `state.json` and
/// rollback journals containing the retired `crt` key still deserialize.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderingState {
    #[serde(default)]
    pub profile: RenderingProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_opacity_override: Option<f64>,
}

impl Default for RenderingState {
    fn default() -> Self {
        Self {
            profile: RenderingProfile::Balanced,
            bg_opacity_override: None,
        }
    }
}

/// Typography overrides and the lock flag.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypographyState {
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_override_pt: Option<f64>,
}

/// Whether the Coding Agent slot tracks the terminal theme or holds its own theme (RFC-0007 §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentSlotMode {
    /// Follow the main terminal `activeTheme` (default, zero extra friction).
    #[default]
    Follow,
    /// Maintain an independent Coding Agent theme, rendering profile, and composition.
    Independent,
}

impl AgentSlotMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Follow => "follow",
            Self::Independent => "independent",
        }
    }
}

/// Independent Coding Agent TUI theme slot persisted inside `state.json` (RFC-0007 §5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentSlotState {
    #[serde(default)]
    pub mode: AgentSlotMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_theme: Option<ThemeId>,
    #[serde(default)]
    pub surface_mode: AgentSurfaceMode,
    #[serde(default)]
    pub rendering: RenderingState,
    #[serde(default)]
    pub composition: CompositionState,
}

impl Default for AgentSlotState {
    fn default() -> Self {
        Self {
            mode: AgentSlotMode::Follow,
            active_theme: None,
            surface_mode: AgentSurfaceMode::Auto,
            rendering: RenderingState::default(),
            composition: CompositionState::default(),
        }
    }
}

impl AgentSlotState {
    /// True when the agent slot is completely untouched (default Follow mode).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Resolves the effective active theme ID for Coding Agents.
    pub fn effective_theme<'a>(&'a self, terminal_theme: &'a ThemeId) -> &'a ThemeId {
        match self.mode {
            AgentSlotMode::Independent => self.active_theme.as_ref().unwrap_or(terminal_theme),
            AgentSlotMode::Follow => terminal_theme,
        }
    }

    /// Switches the agent slot to independent mode with the given theme.
    pub fn set_independent(&mut self, theme: ThemeId) {
        self.mode = AgentSlotMode::Independent;
        self.active_theme = Some(theme);
    }

    /// Resets the agent slot back to following the main terminal theme.
    pub fn set_follow(&mut self) {
        self.mode = AgentSlotMode::Follow;
        self.active_theme = None;
        self.composition.clear();
    }
}

/// The complete `state.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct State {
    pub schema_version: u32,
    pub generation: u64,
    pub active_theme: ThemeId,
    #[serde(default)]
    pub appearance_mode: AppearanceMode,
    #[serde(default)]
    pub pairing: Pairing,
    #[serde(default)]
    pub composition: CompositionState,
    #[serde(default)]
    pub rendering: RenderingState,
    #[serde(default)]
    pub typography: TypographyState,
    #[serde(default, skip_serializing_if = "AgentSlotState::is_default")]
    pub agent: AgentSlotState,
    pub updated_at: String,
}

impl State {
    /// Fresh state for a first run.
    pub fn new(active_theme: ThemeId, now: &str) -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            generation: 1,
            active_theme,
            appearance_mode: AppearanceMode::Manual,
            pairing: Pairing::default(),
            composition: CompositionState::default(),
            rendering: RenderingState::default(),
            typography: TypographyState::default(),
            agent: AgentSlotState::default(),
            updated_at: now.to_string(),
        }
    }

    /// Loads `state.json`, returning `None` when it does not exist yet.
    pub fn load(platform: &dyn Platform, paths: &KisekiPaths) -> Result<Option<Self>> {
        let Some(raw) = platform.read_to_string(&paths.state_file())? else {
            return Ok(None);
        };
        let state: State = serde_json::from_str(&raw).map_err(|error| {
            KisekiError::State(format!("{}: {error}", paths.state_file().display()))
        })?;
        if state.schema_version != STATE_SCHEMA_VERSION {
            return Err(KisekiError::State(format!(
                "state.json schemaVersion {} is not supported (expected {STATE_SCHEMA_VERSION})",
                state.schema_version
            )));
        }
        Ok(Some(state))
    }

    /// Loads the state or synthesises a first-run document.
    pub fn load_or_initial(
        platform: &dyn Platform,
        paths: &KisekiPaths,
        fallback_theme: &ThemeId,
    ) -> Result<Self> {
        Ok(Self::load(platform, paths)?
            .unwrap_or_else(|| Self::new(fallback_theme.clone(), &platform.now_rfc3339())))
    }

    /// Writes `state.json` atomically. Does not touch `state.gen`.
    pub fn save(&self, platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
        self.save_with_sync(platform, paths, SyncMode::Full)
    }

    /// Writes `state.json` atomically under the given [`SyncMode`].
    pub fn save_with_sync(
        &self,
        platform: &dyn Platform,
        paths: &KisekiPaths,
        sync: SyncMode,
    ) -> Result<()> {
        let mut encoded = serde_json::to_vec_pretty(self)
            .map_err(|error| KisekiError::Json(error.to_string()))?;
        encoded.push(b'\n');
        reject_read_only(
            platform.write_preserving_symlinks_with_sync(&paths.state_file(), &encoded, sync)?,
            &paths.state_file(),
        )?;
        Ok(())
    }

    /// Increments the generation and stamps `updatedAt`.
    pub fn bump(&mut self, now: &str) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.updated_at = now.to_string();
        self.generation
    }

    /// Writes `state.gen` atomically. Called *after* `save`.
    pub fn write_gen(&self, platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
        self.write_gen_with_sync(platform, paths, SyncMode::Full)
    }

    /// Writes `state.gen` atomically under the given [`SyncMode`].
    pub fn write_gen_with_sync(
        &self,
        platform: &dyn Platform,
        paths: &KisekiPaths,
        sync: SyncMode,
    ) -> Result<()> {
        let payload = format!("{}\n", self.generation);
        reject_read_only(
            platform.write_preserving_symlinks_with_sync(
                &paths.gen_file(),
                payload.as_bytes(),
                sync,
            )?,
            &paths.gen_file(),
        )?;
        Ok(())
    }

    /// Reads `state.gen`, tolerating a missing or malformed file.
    pub fn read_gen(platform: &dyn Platform, paths: &KisekiPaths) -> Result<Option<u64>> {
        let Some(raw) = platform.read_to_string(&paths.gen_file())? else {
            return Ok(None);
        };
        Ok(raw.trim().parse::<u64>().ok())
    }

    /// Saves the state and then advances the generation file.
    pub fn commit(&mut self, platform: &dyn Platform, paths: &KisekiPaths) -> Result<u64> {
        self.commit_with_durability(platform, paths, Durability::Full)
    }

    /// Saves the state and advances `state.gen` according to `durability`.
    ///
    /// Under `Batch`, `state.json` is file-synced before `state.gen` is renamed
    /// and the parent directory is synced once at the end, keeping `state.json`
    /// durable ahead of `state.gen` with half as many fsyncs.
    pub fn commit_with_durability(
        &mut self,
        platform: &dyn Platform,
        paths: &KisekiPaths,
        durability: Durability,
    ) -> Result<u64> {
        let generation = self.bump(&platform.now_rfc3339());
        match durability {
            Durability::Full => {
                self.save_with_sync(platform, paths, SyncMode::Full)?;
                self.write_gen_with_sync(platform, paths, SyncMode::Full)?;
            }
            Durability::Batch => {
                self.save_with_sync(platform, paths, SyncMode::FileOnly)?;
                self.write_gen_with_sync(platform, paths, SyncMode::AtomicNoSync)?;
                platform.sync_dir(paths.config_dir())?;
            }
            Durability::None => {
                self.save_with_sync(platform, paths, SyncMode::AtomicNoSync)?;
                self.write_gen_with_sync(platform, paths, SyncMode::AtomicNoSync)?;
            }
        }
        Ok(generation)
    }

    /// True when any layer composition is active.
    pub fn has_composition(&self) -> bool {
        !self.composition.is_empty()
    }
}

// ---------------------------------------------------------------------------
// config.toml
// ---------------------------------------------------------------------------

/// Community theme gallery settings (`config.toml` `[gallery]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GalleryConfig {
    /// Ordered list of gallery `index.json` URLs or local file paths.
    /// Empty uses Kiseki's built-in official sources.
    pub sources: Vec<String>,
    /// Optional proxy prefix prepended to GitHub archive URLs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_proxy: Option<String>,
    /// Local index cache TTL in seconds (default: 900 = 15 minutes).
    pub cache_ttl_secs: u64,
}

impl Default for GalleryConfig {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            github_proxy: None,
            cache_ttl_secs: 900,
        }
    }
}

/// Release update channel (`stable` | `beta`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    /// Stable releases (`v2.*` without prerelease suffix; while no stable v2
    /// release exists yet, falls back to the latest `v2.*` prerelease and
    /// automatically graduates to stable once released).
    #[default]
    Stable,
    /// Beta / prerelease channel (always tracks the highest SemVer across
    /// both stable and prerelease `v2.*` releases).
    Beta,
}

impl UpdateChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    pub const fn is_stable(&self) -> bool {
        matches!(self, Self::Stable)
    }

    pub const fn is_beta(&self) -> bool {
        matches!(self, Self::Beta)
    }
}

impl std::fmt::Display for UpdateChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for UpdateChannel {
    type Err = KisekiError;

    fn from_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stable" | "release" => Ok(Self::Stable),
            "beta" | "prerelease" | "pre" => Ok(Self::Beta),
            other => Err(KisekiError::other(format!(
                "invalid update channel {other:?}; expected `stable` or `beta`"
            ))),
        }
    }
}

/// `config.toml` — long-lived user preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Config {
    /// Prompt integration behaviour chosen during `init`.
    pub prompt_policy: PromptPolicy,
    /// Adapter allow-list. `None` means "auto-detect everything installed".
    pub enabled_adapters: Option<Vec<String>>,
    /// Coding Agent adapters explicitly selected by the user via Space multi-select (RFC-0007 §5.2).
    /// `None` means the user has not chosen agent targets yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_targets: Option<Vec<String>>,
    /// Global artifacts-only mode.
    pub render_only: bool,
    /// Opt-in `theme` / `themes` aliases.
    pub shell_aliases: bool,
    /// When true, `kiseki font` cannot change the theme stack.
    pub font_locked: bool,
    /// Point-size scale for macOS CoreText vs Windows 96 DPI.
    pub dpi_scale: f64,
    /// Check for updates once a day (opt-in).
    pub auto_update_check: bool,
    /// Release update channel (`stable` | `beta`). Omitted when `stable`
    /// for backward compatibility with older Kiseki binaries.
    #[serde(default, skip_serializing_if = "UpdateChannel::is_stable")]
    pub update_channel: UpdateChannel,
    /// Extra theme directories to scan for community packs.
    pub theme_dirs: Vec<PathBuf>,
    /// Persistence strategy for transaction writes (`full` | `batch` | `none`).
    pub durability: Durability,
    /// Display language preference (`auto` | `zh` | `en`). Omitted when `auto`
    /// for backward compatibility with older Kiseki binaries.
    #[serde(default, skip_serializing_if = "LangPreference::is_auto")]
    pub lang: LangPreference,
    /// Community theme gallery index sources, cache TTL and optional GitHub proxy.
    #[serde(default)]
    pub gallery: GalleryConfig,
    /// Opt-in dedicated `Kiseki Agent` terminal profile for side-by-side dual theming (RFC-0007 §5.3).
    #[serde(default, skip_serializing_if = "is_false")]
    pub agent_terminal_profile: bool,
    /// Opt-in in-place terminal auto-switch when launching opted-in Coding Agents (`kiseki agent switch on`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub agent_auto_switch: bool,
    /// Opt-in transparent Kiseki HUD extension for Pi Coding Agent (`kiseki agent hud on`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub agent_hud: bool,
    /// Prompt toolchain visibility configuration (`[prompt]` in `config.toml`).
    /// Omitted when at built-in defaults (Tier 1 + Tier 2) for backward compatibility.
    #[serde(default, skip_serializing_if = "PromptToolchainConfig::is_default")]
    pub prompt: PromptToolchainConfig,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prompt_policy: PromptPolicy::ManagedTemplate,
            enabled_adapters: None,
            agent_targets: None,
            render_only: false,
            shell_aliases: false,
            font_locked: false,
            dpi_scale: kiseki_types::DEFAULT_MACOS_DPI_SCALE,
            auto_update_check: false,
            update_channel: UpdateChannel::Stable,
            theme_dirs: Vec::new(),
            durability: Durability::Batch,
            lang: LangPreference::Auto,
            gallery: GalleryConfig::default(),
            agent_terminal_profile: false,
            agent_auto_switch: false,
            agent_hud: false,
            prompt: PromptToolchainConfig::default(),
        }
    }
}

impl Config {
    /// Loads `config.toml`, returning defaults when it does not exist.
    pub fn load(platform: &dyn Platform, paths: &KisekiPaths) -> Result<Self> {
        let Some(raw) = platform.read_to_string(&paths.config_file())? else {
            return Ok(Self::default());
        };
        toml::from_str(&raw).map_err(|error| {
            KisekiError::State(format!("{}: {error}", paths.config_file().display()))
        })
    }

    /// Writes `config.toml` atomically.
    pub fn save(&self, platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
        let encoded = toml::to_string_pretty(self)
            .map_err(|error| KisekiError::State(format!("config.toml: {error}")))?;
        platform.create_dir_all(paths.config_dir())?;
        reject_read_only(
            platform.write_preserving_symlinks(&paths.config_file(), encoded.as_bytes())?,
            &paths.config_file(),
        )?;
        Ok(())
    }

    /// True when `adapter` is enabled by the current configuration.
    pub fn adapter_enabled(&self, adapter: &str) -> bool {
        self.enabled_adapters
            .as_ref()
            .is_none_or(|list| list.iter().any(|entry| entry == adapter))
    }
}

// ---------------------------------------------------------------------------
// preview/recovery.json
// ---------------------------------------------------------------------------

/// Written before a live preview mutates anything, so a crash can restore the
/// pre-preview state without user intervention.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewRecovery {
    pub schema_version: u32,
    pub pid: u32,
    pub started_at: String,
    pub preview_theme: ThemeId,
    pub previous_state: State,
}

impl PreviewRecovery {
    pub fn load(platform: &dyn Platform, paths: &KisekiPaths) -> Result<Option<Self>> {
        let Some(raw) = platform.read_to_string(&paths.preview_recovery_file())? else {
            return Ok(None);
        };
        serde_json::from_str(&raw)
            .map(Some)
            .map_err(|error| KisekiError::State(format!("preview recovery: {error}")))
    }

    pub fn save(&self, platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
        platform.create_dir_all(&paths.preview_dir())?;
        let encoded = serde_json::to_string_pretty(self)
            .map_err(|error| KisekiError::Json(error.to_string()))?;
        platform.write_preserving_symlinks(
            &paths.preview_recovery_file(),
            format!("{encoded}\n").as_bytes(),
        )?;
        Ok(())
    }

    /// True when the process that started the preview is still running.
    pub fn is_owner_alive(&self, platform: &dyn Platform) -> bool {
        platform.process_alive(self.pid)
    }
}

/// Zero-persistent-side-effect preview lifecycle.
pub struct PreviewSession;

impl PreviewSession {
    /// Starts a preview: records the current state and the previewed theme.
    ///
    /// Deliberately does **not** write `state.json` or `state.gen`.
    pub fn begin(
        platform: &dyn Platform,
        paths: &KisekiPaths,
        current: &State,
        preview_theme: ThemeId,
    ) -> Result<PreviewRecovery> {
        let recovery = PreviewRecovery {
            schema_version: STATE_SCHEMA_VERSION,
            pid: std::process::id(),
            started_at: platform.now_rfc3339(),
            preview_theme,
            previous_state: current.clone(),
        };
        recovery.save(platform, paths)?;
        platform.create_dir_all(&paths.preview_dir())?;
        platform.write_preserving_symlinks(
            &paths.preview_lock_file(),
            format!("pid={}\n", std::process::id()).as_bytes(),
        )?;
        Ok(recovery)
    }

    /// Restores the pre-preview state and clears the recovery files.
    pub fn abort(platform: &dyn Platform, paths: &KisekiPaths) -> Result<Option<PreviewRecovery>> {
        let Some(recovery) = PreviewRecovery::load(platform, paths)? else {
            return Ok(None);
        };
        recovery.previous_state.save(platform, paths)?;
        recovery.previous_state.write_gen(platform, paths)?;
        Self::clear(platform, paths)?;
        Ok(Some(recovery))
    }

    /// Reaps a crashed preview, leaving a live one alone.
    pub fn recover_stale(
        platform: &dyn Platform,
        paths: &KisekiPaths,
    ) -> Result<Option<PreviewRecovery>> {
        let Some(recovery) = PreviewRecovery::load(platform, paths)? else {
            return Ok(None);
        };
        if recovery.is_owner_alive(platform) {
            return Ok(None);
        }
        recovery.previous_state.save(platform, paths)?;
        recovery.previous_state.write_gen(platform, paths)?;
        Self::clear(platform, paths)?;
        Ok(Some(recovery))
    }

    /// Removes the recovery marker and lock without restoring anything.
    pub fn clear(platform: &dyn Platform, paths: &KisekiPaths) -> Result<()> {
        platform.remove_file(&paths.preview_recovery_file())?;
        platform.remove_file(&paths.preview_lock_file())?;
        Ok(())
    }

    /// True when a recovery marker exists.
    pub fn is_active(platform: &dyn Platform, paths: &KisekiPaths) -> Result<bool> {
        Ok(platform.exists(&paths.preview_recovery_file()))
    }
}

/// Convenience: a state file path under an arbitrary root (tests/tools).
pub fn state_path(root: &Path) -> PathBuf {
    root.join("state.json")
}

/// Engine state is authoritative: a read-only `state.json`/`state.gen`/`config`
/// must be a hard error, never a silent no-op that leaves the shell stale.
fn reject_read_only(outcome: WriteOutcome, path: &Path) -> Result<()> {
    match outcome {
        WriteOutcome::Written { .. } => Ok(()),
        WriteOutcome::SkippedReadOnly { reason, .. } => Err(KisekiError::State(format!(
            "{} is read-only ({reason}); kiseki cannot record state",
            path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_platform::MockPlatform;

    fn platform() -> (tempfile::TempDir, MockPlatform) {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        (dir, platform)
    }

    fn theme(id: &str) -> ThemeId {
        ThemeId::new(id).unwrap()
    }

    #[test]
    fn state_roundtrips_and_validates_schema_version() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let mut state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        state.rendering.profile = RenderingProfile::Ultra;
        state.rendering.bg_opacity_override = Some(0.55);
        state.composition.atmosphere = Some(theme("shinkai-rain"));
        state.save(&platform, &paths).unwrap();

        let loaded = State::load(&platform, &paths).unwrap().unwrap();
        assert_eq!(loaded, state);

        // Legacy `state.json` carrying the retired `crt` key must still load.
        let raw = platform
            .read_to_string(&paths.state_file())
            .unwrap()
            .unwrap();
        let mut legacy: serde_json::Value = serde_json::from_str(&raw).unwrap();
        legacy["rendering"]["crt"] = serde_json::json!(true);
        platform
            .write_preserving_symlinks(&paths.state_file(), legacy.to_string().as_bytes())
            .unwrap();
        assert_eq!(State::load(&platform, &paths).unwrap().unwrap(), state);

        let mut corrupted: serde_json::Value = serde_json::from_str(&raw).unwrap();
        corrupted["schemaVersion"] = serde_json::json!(99);
        platform
            .write_preserving_symlinks(&paths.state_file(), corrupted.to_string().as_bytes())
            .unwrap();
        assert!(State::load(&platform, &paths).is_err());
    }

    #[test]
    fn missing_state_returns_none_and_initial_is_generation_one() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        assert_eq!(State::load(&platform, &paths).unwrap(), None);
        let state = State::load_or_initial(&platform, &paths, &theme("nerv-eva")).unwrap();
        assert_eq!(state.generation, 1);
        assert_eq!(state.active_theme.as_str(), "nerv-eva");
    }

    #[test]
    fn commit_writes_state_then_gen_and_is_monotonic() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let mut state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        assert_eq!(state.commit(&platform, &paths).unwrap(), 2);
        assert_eq!(
            platform.read_to_string(&paths.gen_file()).unwrap().unwrap(),
            "2\n"
        );
        assert_eq!(state.commit(&platform, &paths).unwrap(), 3);
        assert_eq!(State::read_gen(&platform, &paths).unwrap(), Some(3));
        assert_eq!(
            State::load(&platform, &paths).unwrap().unwrap().generation,
            3
        );
    }

    #[test]
    fn gen_read_tolerates_garbage_and_absence() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        assert_eq!(State::read_gen(&platform, &paths).unwrap(), None);
        platform
            .write_preserving_symlinks(&paths.gen_file(), b"not-a-number\n")
            .unwrap();
        assert_eq!(State::read_gen(&platform, &paths).unwrap(), None);
    }

    #[test]
    fn config_defaults_and_roundtrip() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let default = Config::load(&platform, &paths).unwrap();
        assert_eq!(default, Config::default());
        assert_eq!(default.prompt_policy, PromptPolicy::ManagedTemplate);
        assert!(default.adapter_enabled("ghostty"));

        let config = Config {
            prompt_policy: PromptPolicy::PaletteOnly,
            enabled_adapters: Some(vec!["ghostty".to_string()]),
            agent_targets: Some(vec!["claude-code".to_string(), "opencode".to_string()]),
            agent_terminal_profile: true,
            agent_auto_switch: true,
            agent_hud: true,
            render_only: true,
            shell_aliases: true,
            font_locked: true,
            dpi_scale: 1.5,
            auto_update_check: true,
            update_channel: UpdateChannel::Beta,
            theme_dirs: vec![PathBuf::from("/themes/extra")],
            durability: Durability::Full,
            lang: LangPreference::En,
            gallery: GalleryConfig {
                sources: vec!["https://example.com/gallery/index.json".to_string()],
                github_proxy: Some("https://mirror.example/".to_string()),
                cache_ttl_secs: 600,
            },
            prompt: PromptToolchainConfig {
                preset: kiseki_types::PromptToolchainPreset::Default,
                enable: vec![
                    kiseki_types::PromptToolchain::Docker,
                    kiseki_types::PromptToolchain::Kubectl,
                ],
                disable: vec![kiseki_types::PromptToolchain::Php],
            },
        };
        config.save(&platform, &paths).unwrap();
        let loaded = Config::load(&platform, &paths).unwrap();
        assert_eq!(loaded, config);
        assert!(loaded.adapter_enabled("ghostty"));
        assert!(!loaded.adapter_enabled("zsh"));

        // Default `stable` omits `updateChannel` for backward compatibility.
        let stable_cfg = Config::default();
        stable_cfg.save(&platform, &paths).unwrap();
        let raw_toml = platform
            .read_to_string(&paths.config_file())
            .unwrap()
            .unwrap();
        assert!(!raw_toml.contains("updateChannel"), "{raw_toml}");
        assert!(!raw_toml.contains("[prompt]"), "{raw_toml}");
        assert_eq!(
            "stable".parse::<UpdateChannel>().unwrap(),
            UpdateChannel::Stable
        );
        assert_eq!(
            "beta".parse::<UpdateChannel>().unwrap(),
            UpdateChannel::Beta
        );
        assert_eq!(
            "prerelease".parse::<UpdateChannel>().unwrap(),
            UpdateChannel::Beta
        );
        assert!("nightly".parse::<UpdateChannel>().is_err());
    }

    #[test]
    fn durability_defaults_to_batch_and_parses_all_variants() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        platform
            .write_preserving_symlinks(&paths.config_file(), b"renderOnly = true\n")
            .unwrap();
        let loaded = Config::load(&platform, &paths).unwrap();
        assert_eq!(loaded.durability, Durability::Batch);
        assert!(loaded.render_only);

        for (raw, expected) in [
            ("durability = \"full\"\n", Durability::Full),
            ("durability = \"batch\"\n", Durability::Batch),
            ("durability = \"none\"\n", Durability::None),
        ] {
            platform
                .write_preserving_symlinks(&paths.config_file(), raw.as_bytes())
                .unwrap();
            assert_eq!(
                Config::load(&platform, &paths).unwrap().durability,
                expected
            );
        }
    }

    #[test]
    fn commit_with_durability_respects_sync_modes() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();

        let mut state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        platform.reset_sync_stats();
        state
            .commit_with_durability(&platform, &paths, Durability::Batch)
            .unwrap();
        let stats = platform.sync_stats();
        assert_eq!(stats.file_only_writes, 1);
        assert_eq!(stats.no_sync_writes, 1);
        assert_eq!(stats.dir_syncs, 1);
        assert_eq!(stats.full_writes, 0);

        platform.reset_sync_stats();
        state
            .commit_with_durability(&platform, &paths, Durability::None)
            .unwrap();
        let stats = platform.sync_stats();
        assert_eq!(stats.no_sync_writes, 2);
        assert_eq!(stats.dir_syncs, 0);
        assert_eq!(stats.full_writes, 0);
    }

    #[test]
    fn composition_helpers() {
        let mut composition = CompositionState::default();
        assert!(composition.is_empty());
        composition.palette = Some(theme("kyoto-sakura"));
        composition.typography = Some(theme("starlight-8bit"));
        assert!(!composition.is_empty());
        assert_eq!(composition.referenced().len(), 2);
        composition.clear();
        assert!(composition.is_empty());
    }

    #[test]
    fn preview_begin_never_touches_state_and_abort_restores() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let original = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        original.save(&platform, &paths).unwrap();
        original.write_gen(&platform, &paths).unwrap();

        let recovery =
            PreviewSession::begin(&platform, &paths, &original, theme("kyoto-sakura")).unwrap();
        assert_eq!(recovery.preview_theme.as_str(), "kyoto-sakura");
        assert!(PreviewSession::is_active(&platform, &paths).unwrap());
        // state.json and state.gen are untouched by the preview.
        assert_eq!(State::load(&platform, &paths).unwrap().unwrap(), original);
        assert_eq!(State::read_gen(&platform, &paths).unwrap(), Some(1));

        let aborted = PreviewSession::abort(&platform, &paths).unwrap().unwrap();
        assert_eq!(aborted.previous_state, original);
        assert!(!PreviewSession::is_active(&platform, &paths).unwrap());
    }

    #[test]
    fn crashed_preview_is_recovered_when_the_pid_is_dead() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let original = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        original.save(&platform, &paths).unwrap();
        original.write_gen(&platform, &paths).unwrap();

        // Simulate a crash: write the recovery marker with a dead PID.
        let recovery = PreviewRecovery {
            schema_version: STATE_SCHEMA_VERSION,
            pid: 999_999,
            started_at: "2026-11-26T09:16:00Z".to_string(),
            preview_theme: theme("kyoto-sakura"),
            previous_state: original.clone(),
        };
        recovery.save(&platform, &paths).unwrap();
        platform.set_pid_alive(999_999, false);

        let recovered = PreviewSession::recover_stale(&platform, &paths)
            .unwrap()
            .unwrap();
        assert_eq!(recovered.previous_state, original);
        assert!(!PreviewSession::is_active(&platform, &paths).unwrap());
        assert_eq!(State::load(&platform, &paths).unwrap().unwrap(), original);
    }

    #[test]
    fn live_preview_is_left_alone() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        let recovery = PreviewRecovery {
            schema_version: STATE_SCHEMA_VERSION,
            pid: 4242,
            started_at: "2026-11-26T09:16:00Z".to_string(),
            preview_theme: theme("kyoto-sakura"),
            previous_state: state,
        };
        recovery.save(&platform, &paths).unwrap();
        platform.set_pid_alive(4242, true);
        assert!(PreviewSession::recover_stale(&platform, &paths)
            .unwrap()
            .is_none());
        assert!(PreviewSession::is_active(&platform, &paths).unwrap());
    }

    #[cfg(unix)]
    fn make_read_only(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444)).unwrap();
    }

    #[cfg(unix)]
    fn make_writable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn read_only_engine_files_are_a_hard_error() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        state.save(&platform, &paths).unwrap();
        state.write_gen(&platform, &paths).unwrap();
        Config::default().save(&platform, &paths).unwrap();

        make_read_only(&paths.state_file());
        let error = state.save(&platform, &paths).unwrap_err();
        assert!(matches!(error, KisekiError::State(_)), "{error}");
        assert!(error.to_string().contains("read-only"), "{error}");
        make_writable(&paths.state_file());

        make_read_only(&paths.gen_file());
        let error = state.write_gen(&platform, &paths).unwrap_err();
        assert!(matches!(error, KisekiError::State(_)), "{error}");
        make_writable(&paths.gen_file());

        make_read_only(&paths.config_file());
        let error = Config::default().save(&platform, &paths).unwrap_err();
        assert!(matches!(error, KisekiError::State(_)), "{error}");
        make_writable(&paths.config_file());

        // The writable path still works after the check.
        state.write_gen(&platform, &paths).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn commit_fails_on_a_read_only_state_file() {
        let (_dir, platform) = platform();
        let paths = platform.paths().clone();
        let mut state = State::new(theme("nerv-eva"), "2026-11-26T09:15:00Z");
        state.save(&platform, &paths).unwrap();
        make_read_only(&paths.state_file());
        let error = state.commit(&platform, &paths).unwrap_err();
        assert!(matches!(error, KisekiError::State(_)), "{error}");
        // `state.gen` was never advanced, so shells never see a half-commit.
        assert_eq!(State::read_gen(&platform, &paths).unwrap(), None);
        make_writable(&paths.state_file());
    }

    #[test]
    fn agent_slot_state_omits_when_default_and_roundtrips_independent() {
        let mut state = State::new(theme("nerv-eva"), "2026-11-28T16:00:00Z");
        let default_json = serde_json::to_string(&state).unwrap();
        assert!(
            !default_json.contains("\"agent\""),
            "default follow state should omit agent field for v1/v2 backward compat: {default_json}"
        );

        state.agent.set_independent(theme("neon-agent"));
        state.agent.surface_mode = AgentSurfaceMode::Transparent;
        let encoded = serde_json::to_string(&state).unwrap();
        assert!(encoded.contains("\"agent\""));
        let decoded: State = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.agent.mode, AgentSlotMode::Independent);
        assert_eq!(
            decoded
                .agent
                .effective_theme(&decoded.active_theme)
                .as_str(),
            "neon-agent"
        );
        assert_eq!(decoded.agent.surface_mode, AgentSurfaceMode::Transparent);

        state.agent.set_follow();
        assert_eq!(
            state.agent.effective_theme(&state.active_theme).as_str(),
            "nerv-eva"
        );
    }
}
