//! `kiseki` command-line interface.
//!
//! All human-readable output lives in [`ui`]; every command also has a
//! `--json` form for scripts. Interactive selection and the init wizard are
//! delegated to `kiseki-tui`.

pub mod agent_switch;
pub mod deps_install;
pub mod help_i18n;
pub mod powershell_policy;
pub mod release_net;
pub mod self_update;
pub mod ui;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use kiseki_adapters::{
    AdapterKind, AdapterRegistry, DetectionReport, IntegrationTier, PlanOptions,
};
use kiseki_compiler::{compile, CompileInput, CompileOptions};
use kiseki_gallery::{filter_and_sort, GalleryClient, GalleryFilter, GallerySort, OriginRegistry};
use kiseki_pkg::{ThemeEntry, ThemeLibrary, ThemeSource};
use kiseki_platform::{
    capture_env, default_font_dirs, deps, detect, detect_system_lang, font_status,
    fonts::FontScanner, FontInventory, KisekiPaths, Platform, SyncMode, SystemPlatform,
};
use kiseki_schema::{Composition, ResolvedTheme, UserOverrides};
use kiseki_state::{
    AgentSlotMode, AppearanceMode, CompositionState, Config, GalleryConfig, PreviewSession, State,
    UpdateChannel,
};
use kiseki_tui::{
    AgentPreviewInfo, AgentTargetItem, GalleryPickerItem, InitWizardChoices, InitWizardInput,
    PickerAction, PickerCategoryFilter, PickerItem, PreviewImageFetcher, PreviewImageSource,
    PromptToolchainItem,
};
use kiseki_tx::{
    doctor_for_lang, JournalSummary, TargetStatus, TransactionManager, TransactionOptions,
    TransactionReport,
};
use kiseki_types::{
    AgentSurfaceMode, Appearance, Diagnostic, DiagnosticSeverity, EnvContext, KisekiError, Lang,
    LangPreference, PromptPolicy, PromptToolchain, RenderingProfile, Result, ThemeCategory,
    ThemeId,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use ui::Ui;

const CLI_STYLES: Styles = Styles::styled()
    .header(AnsiColor::BrightCyan.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::BrightCyan.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::BrightYellow.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Cyan.on_default())
    .valid(AnsiColor::BrightGreen.on_default())
    .invalid(AnsiColor::BrightRed.on_default().effects(Effects::BOLD));

/// Top-level CLI.
#[derive(Debug, Parser)]
#[command(
    name = "kiseki",
    version,
    styles = CLI_STYLES,
    about = "Kiseki Terminal — Universal anime-aesthetic terminal theming engine (https://kisekiterm.dev)",
    after_help = "Quickstart:\n  kiseki init              Interactive setup wizard (pick a theme + Enter)\n  kiseki pick              Interactive TUI theme picker & Gallery\n  kiseki use nerv-eva      Switch to a specific theme\n  kiseki doctor            Diagnose terminals, fonts, shaders & host configs\n  kiseki rollback          Roll back to the previous snapshot\n\nWebsite & Docs: https://kisekiterm.dev",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Emit machine-readable JSON output.
    #[arg(long, global = true)]
    pub json: bool,
    /// Suppress non-essential human-readable output.
    #[arg(long, short, global = true)]
    pub quiet: bool,
    /// Generate artifacts under `generated/` without modifying any host config.
    #[arg(long, global = true)]
    pub render_only: bool,
    /// Preview the transaction plan without writing to disk.
    #[arg(long, global = true)]
    pub dry_run: bool,
    /// Display language (`auto` | `zh` | `en`; also via `KISEKI_LANG`).
    #[arg(long, global = true)]
    pub lang: Option<String>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Every subcommand.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Switch the active theme (routes to terminal or Coding Agent slot by theme category).
    Use(UseArgs),
    /// Open the interactive TUI theme picker & Gallery.
    Pick(PickArgs),
    /// Manage the Coding Agent TUI theme slot, target agents, and surface transparency.
    Agent(AgentArgs),
    /// Show active theme, environment, and adapter status.
    Status,
    /// Mix palette, syntax, atmosphere, typography, or overrides across themes.
    Compose(ComposeArgs),
    /// Show available profiles for the active theme, or switch the rendering profile.
    Profile {
        /// Target profile name (omit to view current & theme-supported profiles).
        profile: Option<String>,
    },
    /// Toggle live shaders (theme default dynamic tier ↔ `static`).
    Live {
        /// Action: `on` | `off` | `toggle`, or a rendering profile name.
        action: Option<String>,
    },
    /// Set wallpaper opacity (`0.0..1.0` / `off` / `reset`).
    Bg {
        /// Opacity value (`0.0..1.0`), `off`, or `reset`.
        value: String,
    },
    /// Override terminal font stack or point size.
    Font(FontArgs),
    /// Configure prompt integration policy and toolchain segments (`bun`, `uv`, `rust`, `docker`, ...).
    Prompt(PromptArgs),
    /// Launch the interactive setup wizard (detect hosts, migrate v1 & mount).
    Init(InitArgs),
    /// Diagnose terminals, fonts, shaders, and configuration conflicts.
    Doctor(DoctorArgs),
    /// Roll back to a previous transaction snapshot.
    Rollback(RollbackArgs),
    /// Safe escape recovery: force static mode, disable shaders & clear stale previews.
    Recover(RecoverArgs),
    /// List, inspect, validate, scaffold, install, update, or remove theme packs.
    ///
    /// Also supports `kiseki theme [theme-id] info`.
    Theme(ThemeArgs),
    /// Browse, search, and refresh the Kiseki Gallery community registry.
    Gallery(GalleryArgs),
    /// Inspect or install recommended theme fonts.
    Fonts(FontsArgs),
    /// Inspect or install external tools, versions, and remedies.
    Deps(DepsArgs),
    /// Detect and reversibly migrate a legacy Kiseki v1 installation.
    Migrate(MigrateArgs),
    /// Check for and install Kiseki CLI updates, or manage the release channel.
    Update(UpdateArgs),
    /// Internal post-update refresh (re-materialize official themes and generated artifacts).
    #[command(name = "_post-update", hide = true)]
    PostUpdate,
    /// Cleanly detach all host mounts (pass `--purge` to delete local data).
    Uninstall(UninstallArgs),
    /// Emit the zero-fork shell sync initialization script.
    ShellInit {
        /// zsh | bash | fish | pwsh
        shell: String,
    },
    /// Emit shell completion scripts.
    Completions {
        /// bash | zsh | fish | powershell | elvish
        shell: String,
    },
    /// Run Fastfetch with the active theme configuration.
    Fetch,
}

#[derive(Debug, Default, clap::Args)]
pub struct PickArgs {
    /// Start with the Terminal category filter selected (includes universal themes).
    #[arg(long, conflicts_with = "agent")]
    pub terminal: bool,
    /// Start with the Coding Agent category filter selected (includes universal themes).
    #[arg(long, conflicts_with = "terminal")]
    pub agent: bool,
}

#[derive(Debug, clap::Args)]
pub struct AgentArgs {
    #[command(subcommand)]
    pub command: AgentCommand,
}

#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    /// Detect installed Coding Agents and pick which ones Kiseki writes to (Space multi-select).
    Targets(AgentTargetsArgs),
    /// Set Coding Agent surface mode (`auto`, `transparent` for wallpaper/shader pass-through, or `solid`).
    Surface {
        /// Surface transparency mode: `auto`, `transparent`, or `solid`.
        mode: String,
    },
    /// Return the Coding Agent slot to automatically follow the active terminal theme.
    Follow,
    /// Enable, disable, or inspect the optional side-by-side `Kiseki Agent` terminal profile (RFC-0007 §5.3).
    Profile {
        /// Action: `on`, `off`, or `status` (omit to view current status & generated profile paths).
        action: Option<String>,
    },
    /// Enable, disable, or inspect in-place terminal auto-switching when launching opted-in Coding Agents.
    Switch {
        /// Action: `on`, `off`, or `status` (omit to view current auto-switch state and active sessions).
        action: Option<String>,
    },
    /// Enable, disable, or inspect Kiseki's optional transparent 8-Bit HUD extension for Pi Coding Agent.
    Hud {
        /// Action: `on`, `off`, or `status` (omit to view current HUD status and extension path).
        action: Option<String>,
    },
    /// Internal: switch the active terminal in place to the Coding Agent theme for a shell session.
    #[command(hide = true)]
    Enter {
        /// Coding Agent adapter ID entering an interactive session (for example `pi`).
        #[arg(long)]
        agent: Option<String>,
        /// Owning shell PID used for multi-tab reference counting and crash recovery.
        #[arg(long)]
        pid: Option<u32>,
    },
    /// Internal: decode a shell hook's session ledger from stdin into one PID per line.
    #[command(hide = true)]
    SessionPids,
    /// Internal: release a Coding Agent session lease and restore the terminal theme when the last session exits.
    #[command(hide = true)]
    Leave {
        /// Owning shell PID leaving the Coding Agent session.
        #[arg(long)]
        pid: Option<u32>,
        /// Prune exited session PIDs without removing a specific PID.
        #[arg(long)]
        prune: bool,
    },
}

#[derive(Debug, Default, clap::Args)]
pub struct AgentTargetsArgs {
    /// Non-interactively set comma-separated target Coding Agent IDs (e.g. `claude-code,opencode,codex`), or `none` to clear.
    #[arg(long)]
    pub set: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct UseArgs {
    /// Theme ID (for example `nerv-eva`).
    pub theme: String,
    /// Override target slot (`terminal`, `agent`, or `all`); defaults to the theme's manifest category.
    #[arg(long)]
    pub target: Option<String>,
    /// Re-open the interactive Coding Agent target checklist (Space multi-select) before applying.
    #[arg(long)]
    pub select: bool,
    /// Override Coding Agent surface transparency mode (`auto`, `transparent`, or `solid`).
    #[arg(long)]
    pub surface: Option<String>,
    /// Rendering profile override.
    #[arg(long)]
    pub profile: Option<String>,
    /// `auto`, `dark` or `light`.
    #[arg(long)]
    pub appearance: Option<String>,
    /// Try a session-only switch (unsupported hosts fall back to global).
    #[arg(long)]
    pub session: bool,
    /// Limit to comma-separated adapter IDs.
    #[arg(long)]
    pub only: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct ComposeArgs {
    /// Palette layer source theme.
    #[arg(long)]
    pub palette: Option<String>,
    /// Syntax layer source theme.
    #[arg(long)]
    pub syntax: Option<String>,
    /// Atmosphere layer source theme.
    #[arg(long)]
    pub atmosphere: Option<String>,
    /// Typography layer source theme.
    #[arg(long)]
    pub typography: Option<String>,
    /// Overrides layer source theme.
    #[arg(long)]
    pub overrides: Option<String>,
    /// Prompt integration: a theme ID, `palette-only` or `none`.
    #[arg(long)]
    pub prompt: Option<String>,
    /// Clear every layer override.
    #[arg(long)]
    pub reset: bool,
}

#[derive(Debug, clap::Args)]
pub struct FontArgs {
    /// Font Catalog ID, family name, or `reset` (optional when using `--lock` / `--unlock`).
    pub style: Option<String>,
    /// Point size override.
    pub size: Option<f64>,
    /// Prevent later theme switches from changing the stack.
    #[arg(long)]
    pub lock: bool,
    /// Allow theme switches to change the stack again.
    #[arg(long)]
    pub unlock: bool,
}

#[derive(Debug, Default, clap::Args)]
pub struct PromptArgs {
    #[command(subcommand)]
    pub command: Option<PromptCommand>,
}

#[derive(Debug, Subcommand)]
pub enum PromptCommand {
    /// Show active prompt policy, preset, and enabled toolchains.
    Status,
    /// List all built-in prompt toolchains (Tier 1/2/3), triggers, and local detection.
    List,
    /// Interactively toggle prompt toolchains (Space multi-select), or set them with `--set`.
    Toolchains(PromptToolchainsArgs),
    /// Enable one or more prompt toolchains or `@group` shorthands (e.g. `docker`, `kubectl`, `@tier3`, `@cloud`).
    Enable {
        /// Toolchain IDs or `@group` shorthands (space- or comma-separated).
        #[arg(required = true)]
        targets: Vec<String>,
    },
    /// Disable one or more prompt toolchains or `@group` shorthands.
    Disable {
        /// Toolchain IDs or `@group` shorthands to disable (space- or comma-separated).
        #[arg(required = true)]
        targets: Vec<String>,
    },
    /// Set prompt integration policy (`managed-template`, `palette-only`, or `disabled`).
    Policy {
        /// Prompt policy: `managed-template`, `palette-only`, or `disabled`.
        policy: String,
    },
    /// Reset prompt toolchains back to built-in defaults (Tier 1 + Tier 2).
    Reset,
}

#[derive(Debug, Default, clap::Args)]
pub struct PromptToolchainsArgs {
    /// Non-interactively set comma-separated toolchain IDs or groups (e.g. `rust,bun,uv,docker`), or `default`, `all`, `none`.
    #[arg(long)]
    pub set: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct InitArgs {
    /// Enable opt-in `theme` / `themes` aliases.
    #[arg(long)]
    pub aliases: bool,
    /// CI/script mode: safe defaults, never overwrite a prompt config.
    #[arg(long)]
    pub non_interactive: bool,
}

#[derive(Debug, clap::Args)]
pub struct DoctorArgs {
    /// Remove stale locks and recover crashed preview sessions.
    #[arg(long)]
    pub fix: bool,
}

#[derive(Debug, clap::Args)]
pub struct RollbackArgs {
    /// Transaction ID; defaults to the latest.
    pub tx_id: Option<String>,
    /// List recorded transactions instead of rolling back.
    #[arg(long)]
    pub list: bool,
}

#[derive(Debug, clap::Args)]
pub struct RecoverArgs {
    /// Force static mode (required for the safe path).
    #[arg(long)]
    pub safe: bool,
    /// Roll back the latest transaction before recovering.
    #[arg(long)]
    pub rollback: bool,
}

#[derive(Debug, clap::Args)]
pub struct ThemeArgs {
    #[command(subcommand)]
    pub command: ThemeCommand,
}

#[derive(Debug, Subcommand)]
pub enum ThemeCommand {
    /// List built-in, official and community themes.
    List,
    /// Show theme metadata, declared profiles, visuals, and WCAG contrast (`theme [id] info` also works).
    Info {
        /// Optional theme ID (for example `nerv-eva` or `@owner/id`; defaults to the active theme).
        theme: Option<String>,
        /// Disable inline terminal screenshot preview (`KISEKI_NO_PREVIEW=1`).
        #[arg(long)]
        no_preview: bool,
    },
    /// Create a starter community theme pack directory that passes `theme validate`.
    Init {
        /// Theme ID (kebab-case, for example `tokyo-midnight`).
        id: String,
        /// Output directory (defaults to `./<id>`).
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Human-readable display name.
        #[arg(long)]
        name: Option<String>,
        /// Author name written to manifest.json, LICENSE and CREDITS.md.
        #[arg(long, default_value = "Community Contributor")]
        author: String,
        /// Theme appearance (`dark` or `light`).
        #[arg(long, default_value = "dark")]
        appearance: String,
        /// Theme category (`terminal`, `agent`, or `universal`).
        #[arg(long, default_value = "terminal")]
        category: String,
        /// Comma-separated Coding Agent IDs this theme is tuned on (e.g. `claude-code,opencode,codex`).
        #[arg(long)]
        tuned_for: Option<String>,
        /// Include starter GLSL + HLSL live shader templates.
        #[arg(long)]
        with_shader: bool,
        /// Overwrite an existing non-empty directory.
        #[arg(long)]
        force: bool,
    },
    /// Import a single-agent theme (Claude Code JSON, OpenCode JSON, or TextMate .tmTheme) into a standard Kiseki theme pack.
    Import {
        /// Source theme format (`claude-code`, `opencode`, or `tmtheme`).
        #[arg(long)]
        from: String,
        /// Path to the external theme file.
        path: PathBuf,
        /// Override generated theme ID (kebab-case; defaults to the source theme name).
        #[arg(long)]
        id: Option<String>,
        /// Output directory (defaults to `./<id>`).
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Override human-readable theme display name.
        #[arg(long)]
        name: Option<String>,
        /// Author name written to manifest.json, LICENSE, and CREDITS.md.
        #[arg(long, default_value = "Community Contributor")]
        author: String,
        /// Target theme category (`agent`, `universal`, or `terminal`).
        #[arg(long, default_value = "agent")]
        category: String,
        /// Overwrite an existing non-empty output directory.
        #[arg(long)]
        force: bool,
    },
    /// Validate a theme pack directory (Schema + security + naga + WCAG).
    Validate {
        /// Path to the theme pack directory.
        path: PathBuf,
    },
    /// Install a theme from a local directory, `.tar.gz` archive, Gallery ID (`@owner/id` or unambiguous short ID), or `github:owner/repo[@ref][#subpath]`.
    Install {
        /// Local path, `.tar.gz` archive, Gallery ID (`@owner/id` or short ID), or `github:owner/repo[@ref][#subpath]`.
        target: String,
        /// Overwrite an already-installed theme with the same ID.
        #[arg(long)]
        force: bool,
        /// Treat target strictly as a local directory or archive.
        #[arg(long)]
        local: bool,
        /// Treat target strictly as a Gallery ID (`@owner/id` or short ID).
        #[arg(long)]
        gallery: bool,
        /// Skip automatic installation of missing catalog fonts required by this theme.
        #[arg(long)]
        no_fonts: bool,
    },
    /// Update one or all community themes installed from Kiseki Gallery.
    Update {
        /// Optional theme ID to update (omit or pass `--all` to check every installed gallery theme).
        theme: Option<String>,
        /// Check and update every installed gallery theme.
        #[arg(long)]
        all: bool,
    },
    /// Remove a community theme.
    Remove {
        /// Community theme ID to remove.
        theme: String,
    },
}

#[derive(Debug, clap::Args)]
pub struct GalleryArgs {
    #[command(subcommand)]
    pub command: GalleryCommand,
}

#[derive(Debug, Subcommand)]
pub enum GalleryCommand {
    /// Search and rank community themes from configured Gallery index sources.
    Search {
        /// Optional search keyword (matches ID, name, subtitle, tags, author, repo).
        query: Option<String>,
        /// Sort order: trending | downloads | stars | updated | newest.
        #[arg(long, default_value = "trending")]
        sort: String,
        /// Show dark themes only.
        #[arg(long)]
        dark: bool,
        /// Show light themes only.
        #[arg(long)]
        light: bool,
        /// Filter by theme category (`terminal`, `agent`, or `universal`).
        #[arg(long)]
        category: Option<String>,
        /// Filter by Coding Agent ID listed in `tunedFor` (e.g. `claude-code`, `opencode`, `codex`).
        #[arg(long)]
        tuned_for: Option<String>,
        /// Show only themes with live GLSL/HLSL shaders.
        #[arg(long)]
        shader: bool,
        /// Show only themes with wallpapers.
        #[arg(long)]
        wallpaper: bool,
        /// Filter by exact tag name.
        #[arg(long)]
        tag: Option<String>,
        /// Bypass local cache and refresh index before searching.
        #[arg(long)]
        refresh: bool,
    },
    /// Show detailed metadata, capabilities, metrics, and release notes for a Gallery theme.
    Info {
        /// Gallery theme ID (`@owner/id`, or a short ID when unambiguous).
        id: String,
        /// Bypass local cache before fetching details.
        #[arg(long)]
        refresh: bool,
        /// Disable inline terminal screenshot preview (`KISEKI_NO_PREVIEW=1`).
        #[arg(long)]
        no_preview: bool,
    },
    /// Refresh the cached Gallery index immediately.
    Refresh,
    /// List active Gallery index sources.
    Sources,
}

#[derive(Debug, clap::Args)]
pub struct FontsArgs {
    #[command(subcommand)]
    pub command: FontsCommand,
}

#[derive(Debug, clap::Args)]
pub struct DepsArgs {
    #[command(subcommand)]
    pub command: Option<DepsCommand>,
}

#[derive(Debug, Subcommand)]
pub enum DepsCommand {
    /// Download and install external tools (Oh My Posh, Fastfetch, bat, fzf, zoxide) and recommended fonts in parallel.
    Install(DepsInstallArgs),
}

#[derive(Debug, clap::Args)]
pub struct DepsInstallArgs {
    /// Release tag (for example `v2.0.0-beta.2`); defaults to current or latest v2 tag (`KISEKI_VERSION`).
    #[arg(long)]
    pub version: Option<String>,
    /// Skip all font downloads and install CLI tools only.
    #[arg(long)]
    pub skip_fonts: bool,
    /// Install fonts only and skip CLI tools.
    #[arg(long, conflicts_with = "skip_fonts")]
    pub only_fonts: bool,
    /// Install CLI tools only and skip fonts.
    #[arg(long, conflicts_with = "only_fonts")]
    pub only_tools: bool,
    /// Install specific font IDs only (repeatable, for example `--font maple-mono-nf-cn`).
    #[arg(long = "font")]
    pub fonts: Vec<String>,
    /// Force re-downloading and overwriting already-installed dependencies.
    #[arg(long)]
    pub force: bool,
    /// Maximum concurrent downloads (1-16, default 8).
    #[arg(long, default_value_t = deps_install::DEFAULT_CONCURRENCY)]
    pub concurrency: usize,
    /// Preferred mirror region (`cn` or `global`; also via `KISEKI_MIRROR`).
    #[arg(long)]
    pub mirror: Option<String>,
    /// Custom mirror URL(s), comma-separated (also via `KISEKI_DL_BASE`).
    #[arg(long)]
    pub dl_base: Option<String>,
    /// GitHub repository fallback (also via `KISEKI_REPO`).
    #[arg(long)]
    pub repo: Option<String>,
    /// Use a local `deps.tsv` manifest file.
    #[arg(long)]
    pub manifest: Option<PathBuf>,
    /// Use a local `checksums.txt` file.
    #[arg(long)]
    pub checksums: Option<PathBuf>,
    /// Persist the selected display language to `config.toml`.
    #[arg(long)]
    pub save_lang: bool,
}

#[derive(Debug, Subcommand)]
pub enum FontsCommand {
    /// Check local font availability and catalog resolution.
    Status,
    /// List all curated core and community open-source fonts available for installation.
    List {
        /// Bypass local cache and fetch the latest remote font catalog.
        #[arg(long)]
        refresh: bool,
    },
    /// Download and install recommended fonts in parallel (`theme` | `all` | `<font-id>`).
    Install {
        /// Target: `theme` (fonts for active theme), `all` (all 4 core families), or any catalog font ID.
        #[arg(default_value = "theme")]
        target: String,
        /// Release tag (defaults to current or latest v2 tag).
        #[arg(long)]
        version: Option<String>,
        /// Force re-downloading and overwriting installed fonts.
        #[arg(long)]
        force: bool,
        /// Maximum concurrent downloads (1-16, default 8).
        #[arg(long, default_value_t = deps_install::DEFAULT_CONCURRENCY)]
        concurrency: usize,
        /// Preferred mirror region (`cn` or `global`).
        #[arg(long)]
        mirror: Option<String>,
        /// Custom mirror URL(s).
        #[arg(long)]
        dl_base: Option<String>,
        /// GitHub repository fallback.
        #[arg(long)]
        repo: Option<String>,
        /// Use a local `deps.tsv` manifest file.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Use a local `checksums.txt` file.
        #[arg(long)]
        checksums: Option<PathBuf>,
    },
}

#[derive(Debug, clap::Args)]
pub struct MigrateArgs {
    /// Execute the plan (a full read-only backup is always taken first).
    #[arg(long)]
    pub apply: bool,
}

#[derive(Debug, clap::Args)]
pub struct UpdateArgs {
    #[command(subcommand)]
    pub command: Option<UpdateCommand>,
    /// Check for updates without downloading or modifying the binary.
    #[arg(long)]
    pub check: bool,
    /// Override release channel for this run (`stable` | `beta`; also via `KISEKI_CHANNEL`).
    #[arg(long, conflicts_with = "prerelease")]
    pub channel: Option<String>,
    /// Shortcut for `--channel beta` for this run.
    #[arg(long, conflicts_with = "channel")]
    pub prerelease: bool,
    /// Install a specific release tag (for example `v2.0.0-beta.2`; also via `KISEKI_VERSION`).
    #[arg(long)]
    pub version: Option<String>,
    /// Reinstall the current version or allow downgrading to an older `--version`.
    #[arg(long)]
    pub force: bool,
    /// Skip syncing vendored CLI tools (Oh My Posh, Fastfetch, bat, fzf, zoxide) after updating.
    #[arg(long)]
    pub skip_deps: bool,
    /// Also check and update all 4 curated theme font families after updating.
    #[arg(long, conflicts_with = "skip_deps")]
    pub with_fonts: bool,
    /// Skip refreshing bundled official themes and generated configs after updating.
    #[arg(long)]
    pub no_refresh: bool,
    /// Preferred mirror region (`cn` or `global`; also via `KISEKI_MIRROR`).
    #[arg(long)]
    pub mirror: Option<String>,
    /// Custom mirror URL(s), comma-separated (also via `KISEKI_DL_BASE`).
    #[arg(long)]
    pub dl_base: Option<String>,
    /// GitHub repository fallback (also via `KISEKI_REPO`).
    #[arg(long)]
    pub repo: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum UpdateCommand {
    /// Check for available updates without modifying files.
    Check(UpdateCheckArgs),
    /// View or switch the persistent release update channel (`stable` | `beta`).
    Channel(UpdateChannelArgs),
    /// Disable automatic update notices (`config.toml`: `autoUpdateCheck = false`).
    Mute,
    /// Enable automatic update notices (`config.toml`: `autoUpdateCheck = true`).
    Unmute,
}

#[derive(Debug, clap::Args)]
pub struct UpdateCheckArgs {
    /// Override release channel for this check (`stable` | `beta`; also via `KISEKI_CHANNEL`).
    #[arg(long, conflicts_with = "prerelease")]
    pub channel: Option<String>,
    /// Shortcut for `--channel beta` for this check.
    #[arg(long, conflicts_with = "channel")]
    pub prerelease: bool,
    /// Preferred mirror region (`cn` or `global`; also via `KISEKI_MIRROR`).
    #[arg(long)]
    pub mirror: Option<String>,
    /// Custom mirror URL(s), comma-separated (also via `KISEKI_DL_BASE`).
    #[arg(long)]
    pub dl_base: Option<String>,
    /// GitHub repository fallback (also via `KISEKI_REPO`).
    #[arg(long)]
    pub repo: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct UpdateChannelArgs {
    /// Target release channel (`stable` | `beta`); omit to show the current channel.
    pub channel: Option<String>,
    /// Immediately check and apply an update after switching the channel.
    #[arg(long)]
    pub apply: bool,
    /// Allow downgrading when `--apply` switches from a newer beta back to `stable`.
    #[arg(long)]
    pub force: bool,
    /// Preferred mirror region (`cn` or `global`; also via `KISEKI_MIRROR`).
    #[arg(long)]
    pub mirror: Option<String>,
    /// Custom mirror URL(s), comma-separated (also via `KISEKI_DL_BASE`).
    #[arg(long)]
    pub dl_base: Option<String>,
    /// GitHub repository fallback (also via `KISEKI_REPO`).
    #[arg(long)]
    pub repo: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct UninstallArgs {
    /// Also remove installed themes and the transaction journal.
    #[arg(long)]
    pub purge: bool,
}

/// Extracts `--lang <value>` or `--lang=<value>` from raw argv prior to full
/// `clap` parsing so `--help` renders in the requested language.
fn prescan_lang_arg() -> Option<String> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let Some(s) = arg.to_str() else { continue };
        if s == "--" {
            break;
        }
        if s == "--lang" {
            return args.next().and_then(|v| v.to_str().map(str::to_string));
        }
        if let Some(val) = s.strip_prefix("--lang=") {
            return Some(val.to_string());
        }
    }
    None
}

/// Resolves the active display language before `clap` renders `--help`:
/// `--lang` > `KISEKI_LANG` > `config.toml` (`lang`) > system locale (`en` fallback).
pub fn resolve_display_lang(cli_lang: Option<&str>) -> Lang {
    if let Some(raw) = cli_lang.filter(|s| !s.trim().is_empty()) {
        if let Ok(pref) = raw.parse::<LangPreference>() {
            return pref.resolve_with(detect_system_lang);
        }
    }
    if let Ok(raw) = std::env::var("KISEKI_LANG") {
        if let Ok(pref) = raw.parse::<LangPreference>() {
            return pref.resolve_with(detect_system_lang);
        }
    }
    let platform = SystemPlatform::detect();
    let paths = platform.paths().clone();
    if let Ok(cfg) = Config::load(&platform, &paths) {
        if let Some(explicit) = cfg.lang.explicit() {
            return explicit;
        }
    }
    detect_system_lang()
}

/// Normalizes shorthand argument orders before `clap` parsing.
///
/// Specifically rewrites `kiseki theme <theme-id> info [...]` into
/// `kiseki theme info <theme-id> [...]` so both `kiseki theme info [id]` and
/// `kiseki theme [id] info` work identically with any combination of global flags.
pub fn normalize_argv<I, T>(args: I) -> Vec<std::ffi::OsString>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString>,
{
    let mut out: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    if out.len() < 4 {
        return out;
    }

    // Locate the top-level subcommand, skipping global flags (`--json`, `--lang <v>`, ...).
    let mut i = 1usize;
    let mut theme_idx = None;
    while i < out.len() {
        let Some(s) = out[i].to_str() else {
            i += 1;
            continue;
        };
        if s == "--" {
            break;
        }
        if s == "--lang" {
            i += 2;
            continue;
        }
        if s.starts_with('-') {
            i += 1;
            continue;
        }
        if s == "theme" {
            theme_idx = Some(i);
        }
        break;
    }

    let Some(start) = theme_idx else {
        return out;
    };

    const THEME_SUBCOMMANDS: &[&str] = &[
        "list", "info", "init", "import", "validate", "install", "update", "remove", "help",
    ];
    let mut positionals = Vec::new();
    let mut j = start + 1;
    while j < out.len() && positionals.len() < 2 {
        let Some(s) = out[j].to_str() else {
            j += 1;
            continue;
        };
        if s == "--" {
            break;
        }
        if s == "--lang" {
            j += 2;
            continue;
        }
        if s.starts_with('-') {
            j += 1;
            continue;
        }
        positionals.push(j);
        j += 1;
    }

    if positionals.len() == 2 {
        let first = out[positionals[0]].to_str().unwrap_or_default();
        let second = out[positionals[1]].to_str().unwrap_or_default();
        if second == "info" && !THEME_SUBCOMMANDS.contains(&first) {
            out.swap(positionals[0], positionals[1]);
        }
    }

    out
}

/// Runs the CLI, returning the process exit code.
pub fn main_entry() -> i32 {
    kiseki_tui::enable_ansi_support();
    let prescanned_lang = prescan_lang_arg();
    let lang = resolve_display_lang(prescanned_lang.as_deref());
    let cmd = help_i18n::localize_command(Cli::command(), lang);
    let argv = normalize_argv(std::env::args_os());
    let matches = cmd.get_matches_from(argv);
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(err) => err.exit(),
    };
    let json = cli.json;
    // Validate explicit `--lang` so invalid values produce a clear error.
    let resolved_lang = match cli.lang.as_deref() {
        Some(raw) => match raw.parse::<LangPreference>() {
            Ok(pref) => pref.resolve_with(detect_system_lang),
            Err(error) => {
                if json {
                    emit_json(json!({ "ok": false, "error": error.to_string() }));
                } else {
                    Ui::with_lang(cli.quiet, lang).error(&error.to_string());
                }
                return 1;
            }
        },
        None => lang,
    };
    let ui = Ui::with_lang(cli.quiet, resolved_lang);
    let (result, json_emitted) = run_tracked(cli, ui);
    match result {
        Ok(()) => 0,
        Err(error) => {
            if json {
                // A command that already emitted its (single) JSON document
                // must not get a second, empty-looking error document.
                if !json_emitted {
                    emit_json(json!({ "ok": false, "error": error.to_string() }));
                }
            } else {
                ui.error(&error.to_string());
            }
            1
        }
    }
}

/// Executes the parsed CLI.
pub fn run(cli: Cli, ui: Ui) -> Result<()> {
    run_tracked(cli, ui).0
}

fn run_tracked(cli: Cli, ui: Ui) -> (Result<()>, bool) {
    let explicit_lang_pref = cli
        .lang
        .as_deref()
        .and_then(|raw| raw.parse::<LangPreference>().ok());
    let command = cli.command.unwrap_or_else(|| {
        if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
            Command::Pick(PickArgs::default())
        } else {
            Command::Status
        }
    });
    // The shell already captured the ledger. Decoding it needs no host or theme state.
    if matches!(
        command,
        Command::Agent(AgentArgs {
            command: AgentCommand::SessionPids
        })
    ) {
        return (print_agent_session_pids(), false);
    }
    // Rescue, update, and dependency diagnostics can start even when state is unparseable.
    let rescue = matches!(
        command,
        Command::Rollback(_)
            | Command::Recover(_)
            | Command::Deps(_)
            | Command::Update(_)
            | Command::PostUpdate
    );
    let mut app = match App::new(cli.json, cli.render_only, cli.dry_run, ui, rescue) {
        Ok(app) => app,
        Err(error) => return (Err(error), false),
    };
    app.explicit_lang = explicit_lang_pref;
    let result = match command {
        Command::Use(args) => app.use_theme(args),
        Command::Pick(args) => app.pick(args),
        Command::Agent(args) => app.agent(args),
        Command::Status => app.status(),
        Command::Compose(args) => app.compose(args),
        Command::Profile { profile } => app.profile_command(profile),
        Command::Live { action } => app.live(action),
        Command::Bg { value } => app.bg(value),
        Command::Font(args) => app.font(args),
        Command::Prompt(args) => app.prompt(args),
        Command::Init(args) => app.init(args),
        Command::Doctor(args) => app.doctor(args),
        Command::Rollback(args) => app.rollback(args),
        Command::Recover(args) => app.recover(args),
        Command::Theme(args) => app.theme(args),
        Command::Gallery(args) => app.gallery(args),
        Command::Fonts(args) => app.fonts(args),
        Command::Deps(args) => app.deps(args),
        Command::Migrate(args) => app.migrate(args),
        Command::Update(args) => app.update(args),
        Command::PostUpdate => app.post_update(),
        Command::Uninstall(args) => app.uninstall(args),
        Command::ShellInit { shell } => app.shell_init(&shell),
        Command::Completions { shell } => app.completions(&shell),
        Command::Fetch => app.fetch(),
    };
    (result, app.json_emitted)
}

fn print_agent_session_pids() -> Result<()> {
    let snapshot = std::io::read_to_string(std::io::stdin().lock())?;
    let doc: agent_switch::AgentSessionsFile = serde_json::from_str(&snapshot)?;
    // Unix signal zero accepts process groups as well. Only pass strictly positive
    // process IDs through to the shell, after validating the entire document.
    if doc
        .sessions
        .iter()
        .all(|lease| (1..=i32::MAX as u32).contains(&lease.pid))
    {
        let mut stdout = std::io::stdout().lock();
        for lease in doc.sessions {
            writeln!(stdout, "{}", lease.pid)?;
        }
    }
    Ok(())
}

struct App {
    ui: Ui,
    explicit_lang: Option<LangPreference>,
    json: bool,
    json_emitted: bool,
    render_only: bool,
    dry_run: bool,
    platform: SystemPlatform,
    paths: KisekiPaths,
    config: Config,
    state: Option<State>,
    registry: AdapterRegistry,
    library: ThemeLibrary,
    env: EnvContext,
}

impl App {
    fn new(json: bool, render_only: bool, dry_run: bool, ui: Ui, rescue: bool) -> Result<Self> {
        let platform = SystemPlatform::detect().with_dry_run(dry_run);
        let paths = platform.paths().clone();
        let lang = ui.lang();
        let config = match Config::load(&platform, &paths) {
            Ok(config) => config,
            Err(error) => {
                ui.warn(&match lang {
                    Lang::Zh => format!("{error}；已改用默认配置"),
                    Lang::En => format!("{error}; using defaults"),
                });
                Config::default()
            }
        };
        let mut env = detect(&platform, &capture_env());
        env.render_only = render_only || config.render_only;
        let state = match State::load(&platform, &paths) {
            Ok(state) => state,
            // `rollback` / `recover --safe` exist precisely for a corrupted
            // state: warn and continue with no state rather than refusing.
            Err(error) if rescue => {
                ui.warn(&match lang {
                    Lang::Zh => format!("{error}；将在无状态救援模式下继续"),
                    Lang::En => format!("{error}; continuing without state (rescue mode)"),
                });
                None
            }
            Err(error) => return Err(error),
        };
        let library = ThemeLibrary::open(&platform, &config.theme_dirs);
        Ok(Self {
            ui,
            explicit_lang: None,
            json,
            json_emitted: false,
            render_only: render_only || config.render_only,
            dry_run,
            platform,
            paths,
            config,
            state,
            registry: AdapterRegistry::standard(),
            library,
            env,
        })
    }

    fn env(&self) -> &EnvContext {
        &self.env
    }

    /// Persists `config.toml`, unless `--dry-run` promised zero mutations.
    fn save_config(&self) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        self.config.save(&self.platform, &self.paths)
    }

    /// Emits the command's single JSON document and records that stdout is no
    /// longer empty, so `main_entry` never appends a duplicate error document.
    fn emit_json(&mut self, value: serde_json::Value) {
        emit_json(value);
        self.json_emitted = true;
    }

    // ------------------------------------------------------------- helpers
    /// Resolves a user-supplied theme identifier against the local library,
    /// supporting exact `@owner/slug` IDs, normalized `owner/slug` input, and
    /// unambiguous short slugs.
    fn theme_id(&self, raw: &str) -> Result<ThemeId> {
        self.library.resolve_id(&self.platform, raw)
    }

    /// Validates a strict flat short slug for creating or importing a new theme
    /// pack (`manifest.json#id` must never carry an `@owner/` prefix).
    fn new_pack_theme_id(&self, raw: &str) -> Result<ThemeId> {
        ThemeId::new_slug(raw)
    }

    fn load_theme_for_profile(
        &self,
        id: &ThemeId,
        profile: RenderingProfile,
    ) -> Result<kiseki_pkg::LoadedTheme> {
        if self.dry_run {
            self.library
                .load_readonly_for_profile(&self.platform, id, profile)
        } else {
            self.library.load_for_profile(&self.platform, id, profile)
        }
    }

    fn resolve_profile(&self, override_profile: Option<&str>) -> Result<RenderingProfile> {
        match override_profile {
            Some(raw) => raw.parse(),
            None => Ok(self
                .state
                .as_ref()
                .map(|state| state.rendering.profile)
                .unwrap_or_default()),
        }
    }

    fn state_or_initial(&self) -> State {
        self.state.clone().unwrap_or_else(|| {
            State::new(kiseki_pkg::default_theme_id(), &self.platform.now_rfc3339())
        })
    }

    fn composition(&self, state: &State) -> Composition {
        composition_from_state(&state.composition)
    }

    fn load_composition_donors(
        &self,
        composition: &Composition,
        profile: RenderingProfile,
        base: Option<&kiseki_pkg::LoadedTheme>,
    ) -> Result<BTreeMap<ThemeId, kiseki_pkg::LoadedTheme>> {
        let mut donors = BTreeMap::new();
        for id in composition.referenced_themes() {
            if donors.contains_key(id) {
                continue;
            }
            if let Some(loaded) = base.filter(|loaded| &loaded.pack.manifest.id == id) {
                donors.insert(id.clone(), loaded.clone());
            } else {
                donors.insert(id.clone(), self.load_theme_for_profile(id, profile)?);
            }
        }
        Ok(donors)
    }

    fn user_overrides(&self, state: &State) -> UserOverrides {
        UserOverrides {
            bg_opacity: state.rendering.bg_opacity_override,
            font_locked: state.typography.locked || self.config.font_locked,
            font_style: state.typography.style_override.clone(),
            font_size_pt: state.typography.size_override_pt,
            agent_surface_mode: Some(state.agent.surface_mode),
        }
    }

    /// Resolves the theme active in the Coding Agent slot (RFC-0007 §5.1).
    fn resolve_agent_theme(
        &self,
        state: &State,
        terminal_loaded: Option<&kiseki_pkg::LoadedTheme>,
        terminal_resolved: Option<&ResolvedTheme>,
    ) -> Result<ResolvedTheme> {
        if state.agent.mode == AgentSlotMode::Follow {
            if let Some(resolved) = terminal_resolved {
                return Ok(resolved.clone());
            }
        }
        let agent_id = state.agent.effective_theme(&state.active_theme).clone();
        let agent_profile = match state.agent.mode {
            AgentSlotMode::Follow => state.rendering.profile,
            AgentSlotMode::Independent => state.agent.rendering.profile,
        };
        let owned_loaded;
        let agent_loaded = match terminal_loaded {
            Some(loaded) if loaded.pack.manifest.id == agent_id => loaded,
            _ => {
                owned_loaded = self.load_theme_for_profile(&agent_id, agent_profile)?;
                &owned_loaded
            }
        };
        let composition = match state.agent.mode {
            AgentSlotMode::Follow => self.composition(state),
            AgentSlotMode::Independent => composition_from_state(&state.agent.composition),
        };
        let donors =
            self.load_composition_donors(&composition, agent_profile, Some(agent_loaded))?;
        let mut sources = Vec::new();
        for id in composition.referenced_themes() {
            let donor = donors
                .get(id)
                .ok_or_else(|| KisekiError::ThemeNotFound(id.to_string()))?;
            sources.push(donor.pack.clone());
        }
        ResolvedTheme::resolve(
            &agent_loaded.pack,
            agent_profile,
            &composition,
            &self.user_overrides(state),
            &sources,
        )
        .map_err(KisekiError::Compiler)
    }

    fn resolve_with_donors(
        &self,
        loaded: &kiseki_pkg::LoadedTheme,
        state: &State,
        profile: RenderingProfile,
        donors: &BTreeMap<ThemeId, kiseki_pkg::LoadedTheme>,
    ) -> Result<ResolvedTheme> {
        let composition = self.composition(state);
        let mut sources = Vec::new();
        for id in composition.referenced_themes() {
            let donor = donors
                .get(id)
                .ok_or_else(|| KisekiError::ThemeNotFound(id.to_string()))?;
            sources.push(donor.pack.clone());
        }
        ResolvedTheme::resolve(
            &loaded.pack,
            profile,
            &composition,
            &self.user_overrides(state),
            &sources,
        )
        .map_err(KisekiError::Compiler)
    }

    fn resolve(
        &self,
        loaded: &kiseki_pkg::LoadedTheme,
        state: &State,
        profile: RenderingProfile,
    ) -> Result<ResolvedTheme> {
        let composition = self.composition(state);
        let donors = self.load_composition_donors(&composition, profile, Some(loaded))?;
        self.resolve_with_donors(loaded, state, profile, &donors)
    }

    fn font_dirs(&self) -> Vec<PathBuf> {
        let home = self.platform.home_dir();
        default_font_dirs(self.platform.os(), home.as_deref(), &|key| {
            self.platform.env_var(key)
        })
    }

    fn font_inventory_in(&self, dirs: &[PathBuf]) -> FontInventory {
        let cache_file = self.paths.cache_dir().join("font-cache.json");
        let scanner = FontScanner::load_cache(&cache_file);
        let inventory = scanner.scan(dirs);
        if !self.dry_run && (scanner.parses() > 0 || scanner.is_dirty()) {
            scanner.save_cache(&cache_file);
        }
        inventory
    }

    fn font_inventory(&self) -> (Vec<PathBuf>, FontInventory) {
        let dirs = self.font_dirs();
        let inventory = self.font_inventory_in(&dirs);
        (dirs, inventory)
    }

    fn compile_theme_with_donors(
        &self,
        loaded: &kiseki_pkg::LoadedTheme,
        theme: &ResolvedTheme,
        state: &State,
        donors: &BTreeMap<ThemeId, kiseki_pkg::LoadedTheme>,
        shader_validated_for_profile: bool,
    ) -> Result<kiseki_compiler::CompileOutput> {
        let agent_resolved = if state.agent.mode == AgentSlotMode::Independent {
            self.resolve_agent_theme(state, Some(loaded), Some(theme))
                .ok()
        } else {
            None
        };
        self.compile_theme_with_donors_and_agent(
            loaded,
            theme,
            agent_resolved.as_ref(),
            state,
            donors,
            shader_validated_for_profile,
        )
    }

    fn compile_theme_with_donors_and_agent(
        &self,
        loaded: &kiseki_pkg::LoadedTheme,
        theme: &ResolvedTheme,
        agent_theme: Option<&ResolvedTheme>,
        state: &State,
        donors: &BTreeMap<ThemeId, kiseki_pkg::LoadedTheme>,
        shader_validated_for_profile: bool,
    ) -> Result<kiseki_compiler::CompileOutput> {
        self.compile_theme_with_donors_and_agent_opts(
            loaded,
            theme,
            agent_theme,
            state,
            donors,
            shader_validated_for_profile,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn compile_theme_with_donors_and_agent_opts(
        &self,
        loaded: &kiseki_pkg::LoadedTheme,
        theme: &ResolvedTheme,
        agent_theme: Option<&ResolvedTheme>,
        state: &State,
        donors: &BTreeMap<ThemeId, kiseki_pkg::LoadedTheme>,
        shader_validated_for_profile: bool,
        resolve_fonts: bool,
    ) -> Result<kiseki_compiler::CompileOutput> {
        let inventory = if resolve_fonts {
            Some(self.font_inventory().1)
        } else {
            None
        };
        let families = match inventory.as_ref() {
            Some(inv) => {
                let statuses = font_status(&theme.typography.families, inv, self.platform.os());
                kiseki_platform::config_families(&statuses)
            }
            None => Vec::new(),
        };
        // `kiseki compose` may donate the atmosphere (wallpaper + shaders) and
        // the overrides (logo) from other themes. The resolved theme already
        // names the donor's assets, so the compile options must point at the
        // donor's roots as well.
        let composition = &state.composition;
        let atmosphere = composition
            .atmosphere
            .as_ref()
            .and_then(|id| donors.get(id));
        let overrides = composition.overrides.as_ref().and_then(|id| donors.get(id));
        let atmosphere_dir = atmosphere.map(|donor| donor.root.clone());
        let overrides_dir = overrides.map(|donor| donor.root.clone());
        let (glsl, hlsl) = match atmosphere {
            Some(donor) => (donor.glsl.clone(), donor.hlsl.clone()),
            None => (loaded.glsl.clone(), loaded.hlsl.clone()),
        };
        let logo = match overrides {
            Some(donor) => donor.logo.clone(),
            None => loaded.logo.clone(),
        };

        // Resolve independent Coding Agent pack assets, fonts, shaders & logo.
        let mut agent_theme_root: Option<PathBuf> = None;
        let mut agent_atmosphere_dir: Option<PathBuf> = None;
        let mut agent_font_families: Vec<String> = Vec::new();
        let mut agent_glsl: Option<String> = None;
        let mut agent_hlsl: Option<String> = None;
        let mut agent_logo: Option<String> = None;
        if let Some(ag) = agent_theme {
            if ag.id != theme.id || state.agent.mode == AgentSlotMode::Independent {
                if let Some(inv) = inventory.as_ref() {
                    let ag_statuses = font_status(&ag.typography.families, inv, self.platform.os());
                    agent_font_families = kiseki_platform::config_families(&ag_statuses);
                }
                let ag_loaded = if ag.id == loaded.pack.manifest.id {
                    None
                } else {
                    self.load_theme_for_profile(&ag.id, ag.profile).ok()
                };
                let ag_pack_ref = ag_loaded.as_ref().unwrap_or(loaded);
                agent_theme_root = Some(ag_pack_ref.root.clone());

                let ag_atmo_donor = state
                    .agent
                    .composition
                    .atmosphere
                    .as_ref()
                    .and_then(|id| self.load_theme_for_profile(id, ag.profile).ok());
                let ag_ov_donor = state
                    .agent
                    .composition
                    .overrides
                    .as_ref()
                    .and_then(|id| self.load_theme_for_profile(id, ag.profile).ok());

                if let Some(donor) = ag_atmo_donor.as_ref() {
                    agent_atmosphere_dir = Some(donor.root.clone());
                    agent_glsl = donor.glsl.clone();
                    agent_hlsl = donor.hlsl.clone();
                } else {
                    agent_glsl = ag_pack_ref.glsl.clone();
                    agent_hlsl = ag_pack_ref.hlsl.clone();
                }
                agent_logo = ag_ov_donor
                    .as_ref()
                    .and_then(|d| d.logo.clone())
                    .or_else(|| ag_pack_ref.logo.clone());
            }
        }

        let macos_font_scale = self.platform.os() == kiseki_types::OsKind::MacOs
            && state.typography.size_override_pt.is_none();
        let glsl_y_origin = if self.platform.os() == kiseki_types::OsKind::Linux {
            kiseki_shader::GlslYOrigin::BottomLeft
        } else {
            kiseki_shader::GlslYOrigin::TopLeft
        };
        let skip_shader_validation = shader_validated_for_profile
            && composition.atmosphere.is_none()
            && composition.palette.is_none()
            && state.rendering.bg_opacity_override.is_none();
        let switch_targets = self.config.agent_targets.clone().unwrap_or_default();
        let mut options = CompileOptions::new(self.paths.config_dir(), loaded.root.clone())
            .with_prompt_policy(self.config.prompt_policy)
            .with_prompt_toolchains(self.config.prompt.clone())
            .with_aliases(self.config.shell_aliases)
            .with_font_families(families)
            .with_macos_font_scale(macos_font_scale.then_some(self.config.dpi_scale))
            .with_glsl_y_origin(glsl_y_origin)
            .with_atmosphere_dir(atmosphere_dir)
            .with_overrides_dir(overrides_dir)
            .with_skip_shader_validation(skip_shader_validation)
            .with_agent_theme_root(agent_theme_root)
            .with_agent_atmosphere_dir(agent_atmosphere_dir)
            .with_agent_font_families(agent_font_families)
            .with_agent_auto_switch(self.config.agent_auto_switch)
            .with_agent_switch_targets(switch_targets);
        if self.platform.os() == kiseki_types::OsKind::Windows {
            options.windows_vendor_bin = Some(deps::installer_bin(&self.platform));
        }
        compile(
            &CompileInput::new(theme, options)
                .with_agent_theme(agent_theme)
                .with_glsl(glsl.as_deref())
                .with_hlsl(hlsl.as_deref())
                .with_logo(logo.as_deref())
                .with_agent_glsl(agent_glsl.as_deref())
                .with_agent_hlsl(agent_hlsl.as_deref())
                .with_agent_logo(agent_logo.as_deref()),
        )
    }

    fn options(
        &self,
        command: &str,
        cli_only: Option<&str>,
        allow_create: bool,
    ) -> TransactionOptions {
        let (only, explicit_only) = self.effective_only(cli_only);
        TransactionOptions {
            command: command.to_string(),
            render_only: self.render_only,
            dry_run: self.dry_run,
            only,
            explicit_only,
            agent_targets: Vec::new(),
            agent_terminal_profile: self.config.agent_terminal_profile,
            agent_hud: self.config.agent_hud,
            aliases: self.config.shell_aliases,
            prompt_policy: self.config.prompt_policy,
            allow_create_host_files: allow_create,
            require_all_targets: false,
            lock_timeout: kiseki_platform::LOCK_TIMEOUT,
            durability: self.config.durability,
        }
    }

    fn apply(
        &mut self,
        loaded: &kiseki_pkg::LoadedTheme,
        state_after: State,
        profile: RenderingProfile,
        command: &str,
        cli_only: Option<&str>,
        allow_create: bool,
    ) -> Result<TransactionReport> {
        self.apply_inner(
            loaded,
            state_after,
            profile,
            command,
            cli_only,
            allow_create,
            false,
        )
        .map(|(report, _)| report)
    }

    fn apply_with_resolved(
        &mut self,
        loaded: &kiseki_pkg::LoadedTheme,
        state_after: State,
        profile: RenderingProfile,
        command: &str,
        cli_only: Option<&str>,
        allow_create: bool,
    ) -> Result<(TransactionReport, ResolvedTheme)> {
        self.apply_inner(
            loaded,
            state_after,
            profile,
            command,
            cli_only,
            allow_create,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_inner(
        &mut self,
        loaded: &kiseki_pkg::LoadedTheme,
        state_after: State,
        profile: RenderingProfile,
        command: &str,
        cli_only: Option<&str>,
        allow_create: bool,
        require_all_targets: bool,
    ) -> Result<(TransactionReport, ResolvedTheme)> {
        let composition = self.composition(&state_after);
        let donors = self.load_composition_donors(&composition, profile, Some(loaded))?;
        let theme = self.resolve_with_donors(loaded, &state_after, profile, &donors)?;
        // Warm the lazy PATH executable index in parallel with font cache +
        // artifact compilation so `TransactionManager::detect` hits a warm map.
        let output = std::thread::scope(|scope| {
            let platform = &self.platform;
            let warm = scope.spawn(move || {
                let _ = platform.which("pwsh");
            });
            let compiled =
                self.compile_theme_with_donors(loaded, &theme, &state_after, &donors, true);
            let _ = warm.join();
            compiled
        })?;
        let state_before = self.state_or_initial();
        let mut state_after = state_after;
        state_after.active_theme = loaded.pack.manifest.id.clone();
        state_after.rendering.profile = theme.profile;
        let mut options = self.options(command, cli_only, allow_create);
        if state_after.agent.mode == AgentSlotMode::Follow && cli_only.is_none() {
            options.agent_targets = self.config.agent_targets.clone().unwrap_or_default();
        }
        options.require_all_targets = require_all_targets;
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        let report = manager.apply_with_post_commit(
            kiseki_tx::ApplyRequest {
                theme: &theme,
                artifacts: &output.artifacts,
                state_before,
                state_after,
                env: self.env(),
                options,
            },
            || agent_switch::reset_after_terminal_apply(&self.platform, &self.paths),
        )?;
        let blocked = require_all_targets && report.has_blocking_targets();
        if !self.dry_run && !blocked {
            self.state = Some(report.state.clone());
        }
        if !self.config.render_only && !self.render_only && !self.dry_run {
            for diagnostic in output
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Warning)
            {
                self.ui.warn(&diagnostic.message);
            }
        }
        Ok((report, theme))
    }

    /// Resolves the authoritative adapter allow-list.
    ///
    /// `config.enabledAdapters` and `--only` are intersected. Both are
    /// authoritative, so an empty intersection runs *zero* adapters instead of
    /// silently falling back to every detected host.
    fn effective_only(&self, cli_only: Option<&str>) -> (Vec<String>, bool) {
        let requested: Option<Vec<String>> = cli_only.map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect()
        });
        match (self.config.enabled_adapters.as_ref(), requested) {
            (Some(enabled), Some(requested)) => (
                enabled
                    .iter()
                    .filter(|id| requested.iter().any(|only| only == *id))
                    .cloned()
                    .collect(),
                true,
            ),
            (Some(enabled), None) => (enabled.clone(), true),
            (None, Some(requested)) => (requested, true),
            (None, None) => (Vec::new(), false),
        }
    }

    // -------------------------------------------------------------- status
    fn status(&mut self) -> Result<()> {
        let (deps, adapters, (theme, agent_theme, artifacts), cached_update) =
            std::thread::scope(|scope| {
                let deps_handle = scope.spawn(|| self.probe_deps_summary());
                let adapters_handle = scope.spawn(|| self.detect_all());
                let update_handle = scope.spawn(|| {
                    if self.config.auto_update_check {
                        self_update::cached_update_notice(
                            &self.platform,
                            &self.paths,
                            self.config.update_channel,
                        )
                    } else {
                        None
                    }
                });

                let mut theme = None;
                let mut agent_theme = None;
                let mut artifacts = None;
                if let Some(state) = self.state.as_ref() {
                    let profile = state.rendering.profile;
                    if let Ok(loaded) = self.load_theme_for_profile(&state.active_theme, profile) {
                        let composition = self.composition(state);
                        if let Ok(donors) =
                            self.load_composition_donors(&composition, profile, Some(&loaded))
                        {
                            if let Ok(resolved) =
                                self.resolve_with_donors(&loaded, state, profile, &donors)
                            {
                                let resolved_agent = self
                                    .resolve_agent_theme(state, Some(&loaded), Some(&resolved))
                                    .ok();
                                artifacts = self
                                    .compile_theme_with_donors_and_agent_opts(
                                        &loaded,
                                        &resolved,
                                        resolved_agent.as_ref(),
                                        state,
                                        &donors,
                                        true,
                                        false,
                                    )
                                    .ok()
                                    .map(|output| output.artifacts);
                                agent_theme = resolved_agent;
                                theme = Some(resolved);
                            }
                        }
                    }
                }

                let deps = deps_handle.join().expect("deps probe thread panicked");
                let adapters = adapters_handle
                    .join()
                    .expect("adapter detect thread panicked");
                let cached_update = update_handle.join().expect("update notice thread panicked");
                (
                    deps,
                    adapters,
                    (theme, agent_theme, artifacts),
                    cached_update,
                )
            });

        if self.json {
            let mut payload = json!({
                "state": self.state.as_ref().map(state_json),
                "config": {
                    "promptPolicy": self.config.prompt_policy.as_str(),
                    "promptToolchains": {
                        "preset": self.config.prompt.preset.as_str(),
                        "enabled": self.config.prompt.resolve().iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                        "enable": self.config.prompt.enable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                        "disable": self.config.prompt.disable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                    },
                    "renderOnly": self.config.render_only,
                    "aliases": self.config.shell_aliases,
                    "fontLocked": self.config.font_locked,
                    "updateChannel": self.config.update_channel.as_str(),
                    "autoUpdateCheck": self.config.auto_update_check,
                    "agentTargets": self.config.agent_targets,
                    "agentTerminalProfile": self.config.agent_terminal_profile,
                },
                "environment": env_json(self.env()),
                "theme": theme.as_ref().map(theme_json),
                "agentTheme": agent_theme.as_ref().map(theme_json),
                "adapters": adapters.iter().map(|(id, detection)| json!({
                    "id": id,
                    "installed": detection.installed,
                    "path": detection.config_path,
                    "pathKind": detection.path_kind.label(),
                    "active": detection.active_in_session,
                    "notes": detection.notes,
                })).collect::<Vec<_>>(),
                "artifacts": artifacts.as_ref().map(|map| map.paths()),
                "deps": deps,
                "paths": {
                    "config": self.paths.config_dir(),
                    "cache": self.paths.cache_dir(),
                    "data": self.paths.data_dir(),
                },
            });
            if let Some(notice) = cached_update.as_ref() {
                payload["updateAvailable"] = json!({
                    "currentVersion": notice.current_version,
                    "latestVersion": notice.latest_version,
                    "latestTag": notice.latest_tag,
                    "channel": notice.channel,
                    "releaseUrl": notice.release_url,
                });
            }
            self.emit_json(payload);
            return Ok(());
        }

        self.ui.status(
            self.state.as_ref(),
            &self.config,
            self.env(),
            theme.as_ref(),
            agent_theme.as_ref(),
            artifacts.as_ref(),
            &adapters,
            &self.paths,
            &deps,
            cached_update.as_ref(),
        );
        Ok(())
    }

    fn deps(&mut self, args: DepsArgs) -> Result<()> {
        match args.command {
            None => {
                let probes = self.probe_deps();
                if self.json {
                    self.emit_json(json!({ "tools": probes }));
                } else {
                    self.ui.deps(&probes);
                }
                Ok(())
            }
            Some(DepsCommand::Install(install_args)) => {
                if install_args.save_lang && !self.dry_run {
                    let chosen = self.explicit_lang.or_else(|| {
                        self.platform
                            .env_var("KISEKI_LANG")
                            .and_then(|raw| raw.parse::<LangPreference>().ok())
                    });
                    if let Some(pref) = chosen {
                        if !pref.is_auto() && self.config.lang != pref {
                            self.config.lang = pref;
                            let _ = self.save_config();
                        }
                    }
                }
                let opts = deps_install::DepsInstallOptions {
                    version: install_args.version.or_else(|| {
                        self.platform
                            .env_var("KISEKI_VERSION")
                            .filter(|s| !s.is_empty())
                    }),
                    repo: install_args
                        .repo
                        .or_else(|| {
                            self.platform
                                .env_var("KISEKI_REPO")
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| deps_install::DEFAULT_REPO.to_string()),
                    dl_base: install_args.dl_base.or_else(|| {
                        self.platform
                            .env_var("KISEKI_DL_BASE")
                            .filter(|s| !s.is_empty())
                    }),
                    mirror: install_args.mirror.or_else(|| {
                        self.platform
                            .env_var("KISEKI_MIRROR")
                            .filter(|s| !s.is_empty())
                    }),
                    skip_fonts: install_args.skip_fonts,
                    only_fonts: install_args.only_fonts,
                    only_tools: install_args.only_tools,
                    fonts: install_args.fonts,
                    force: install_args.force,
                    concurrency: install_args.concurrency,
                    manifest_file: install_args.manifest,
                    checksums_file: install_args.checksums,
                    dry_run: self.dry_run,
                    json: self.json,
                    quiet: self.ui.quiet(),
                    lang: self.ui.lang(),
                };
                self.run_deps_install(opts)
            }
        }
    }

    fn run_deps_install(&mut self, opts: deps_install::DepsInstallOptions) -> Result<()> {
        let lang = self.ui.lang();
        let report = deps_install::install_dependencies(&self.platform, &self.paths, &opts)?;
        if !report.dry_run && report.summary.installed > 0 {
            let deps_cache = self.paths.cache_dir().join("deps-cache.json");
            let _ = self.platform.remove_file(&deps_cache);
        }
        if self.json {
            self.emit_json(serde_json::to_value(&report).unwrap_or_else(|_| json!({})));
        } else if report.dry_run {
            let title = match lang {
                Lang::Zh => format!("依赖安装预览 ({} · {})", report.tag, report.platform),
                Lang::En => format!(
                    "Dependency Install Preview ({} · {})",
                    report.tag, report.platform
                ),
            };
            self.ui.header(&title);
            for item in &report.items {
                let marker = if item.status == "up-to-date" {
                    lang.pick("✓ 已就绪", "✓ ready")
                } else {
                    lang.pick("↓ 将下载", "↓ download")
                };
                self.ui
                    .bullet(&format!("{:<26} {} ({})", item.dest, marker, item.kind));
            }
            let summary_line = match lang {
                Lang::Zh => format!(
                    "预计下载 {} 项，已就绪 {} 项（--dry-run 未执行写入）",
                    report.summary.planned, report.summary.up_to_date
                ),
                Lang::En => format!(
                    "Planned {} download(s), {} already ready (--dry-run: nothing written)",
                    report.summary.planned, report.summary.up_to_date
                ),
            };
            self.ui.info(&summary_line);
        }
        if !report.ok {
            let err_msg = match lang {
                Lang::Zh => format!(
                    "{} 项依赖安装失败，可运行 `kiseki deps install` 重试",
                    report.summary.failed
                ),
                Lang::En => format!(
                    "{} dependency item(s) failed; run `kiseki deps install` to retry",
                    report.summary.failed
                ),
            };
            return Err(KisekiError::other(err_msg));
        }
        Ok(())
    }

    fn unsupported_profile_error(
        &self,
        theme_id: &str,
        requested: RenderingProfile,
        available: &[RenderingProfile],
    ) -> KisekiError {
        let supported = available
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        let msg = match self.ui.lang() {
            Lang::Zh => format!(
                "主题 `{theme_id}` 未声明 `{}` 档位；本主题支持：{supported}（运行 `kiseki theme {theme_id} info` 查看详情）",
                requested.as_str()
            ),
            Lang::En => format!(
                "theme '{theme_id}' does not declare profile '{}'; supported by this theme: {supported} (run `kiseki theme {theme_id} info` for details)",
                requested.as_str()
            ),
        };
        KisekiError::other(msg)
    }

    // ----------------------------------------------------------------- use
    fn use_theme(&mut self, args: UseArgs) -> Result<()> {
        let id = self.theme_id(&args.theme)?;
        let explicit_profile = args.profile.is_some();
        let profile = self.resolve_profile(args.profile.as_deref())?;
        let mut loaded = self.load_theme_for_profile(&id, profile)?;
        let mut state = self.state_or_initial();

        if let Some(raw_surface) = args.surface.as_deref() {
            state.agent.surface_mode = raw_surface.parse()?;
        }

        let target = match args.target.as_deref() {
            Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "terminal" | "term" => UseTarget::Terminal,
                "agent" => UseTarget::Agent,
                "all" | "universal" | "both" => UseTarget::All,
                other => {
                    let msg = match self.ui.lang() {
                        Lang::Zh => {
                            format!("无效的 --target 值 {other:?}；可选值：terminal、agent 或 all")
                        }
                        Lang::En => {
                            format!("invalid --target {other:?}; expected terminal, agent, or all")
                        }
                    };
                    return Err(KisekiError::other(msg));
                }
            },
            None => match loaded.pack.manifest.category {
                ThemeCategory::Terminal => UseTarget::Terminal,
                ThemeCategory::Agent => UseTarget::Agent,
                ThemeCategory::Universal => UseTarget::All,
            },
        };

        if target == UseTarget::Agent {
            state.agent.set_independent(loaded.pack.manifest.id.clone());
            if explicit_profile {
                state.agent.rendering.profile = profile;
            }
            let command = format!("use {} --target agent", loaded.pack.manifest.id);
            let outcome =
                self.apply_agent_slot(state, &loaded, &command, args.only.as_deref(), args.select)?;
            let Some((report, resolved, targets)) = outcome else {
                if self.json {
                    self.emit_json(json!({ "cancelled": true }));
                } else {
                    self.ui.info(self.ui.lang().pick(
                        "已取消，未修改 Coding Agent 主题",
                        "Cancelled; Coding Agent theme unchanged",
                    ));
                }
                return Ok(());
            };
            if self.json {
                let mut payload = transaction_json(&report);
                payload["slot"] = json!("agent");
                payload["agentTheme"] = theme_json(&resolved);
                payload["agentTargets"] = json!(targets);
                self.emit_json(payload);
            } else {
                self.ui
                    .agent_use_report(&report, &resolved, &targets, self.dry_run);
            }
            return Ok(());
        }

        if target == UseTarget::All {
            state.agent.set_follow();
            if args.only.is_none()
                && (args.select || self.config.agent_targets.is_none())
                && !self.json
                && std::io::stdin().is_terminal()
                && std::io::stdout().is_terminal()
            {
                let detected = self.detect_agent_adapters();
                let preview_resolved = ResolvedTheme::from_pack(&loaded.pack, profile);
                let swatch = ui::swatch_from_resolved(&preview_resolved);
                let Some(chosen) =
                    self.prompt_agent_targets(&loaded.pack.manifest.name, swatch, &detected)?
                else {
                    self.ui.info(self.ui.lang().pick(
                        "已取消，未修改当前主题",
                        "Cancelled; active theme unchanged",
                    ));
                    return Ok(());
                };
                self.persist_agent_targets(&state, &chosen, &format!("use {}", id))?;
            }
        }

        state.active_theme = id.clone();
        if !state.typography.locked && !self.config.font_locked {
            // An unlocked font override applies until the user switches themes
            // (matching `font --lock` / `--unlock` semantics).
            state.typography.style_override = None;
            state.typography.size_override_pt = None;
        }
        if let Some(raw) = args.appearance.as_deref() {
            let (requested, persist) = if raw.eq_ignore_ascii_case("auto") {
                state.appearance_mode = AppearanceMode::Auto;
                (Some(self.env.system_appearance), None)
            } else {
                let appearance: Appearance = raw.parse()?;
                state.appearance_mode = AppearanceMode::Manual;
                (Some(appearance), Some(appearance))
            };
            if let Some(appearance) = requested {
                let paired = match appearance {
                    Appearance::Light => state.pairing.light.clone(),
                    Appearance::Dark => state.pairing.dark.clone(),
                };
                if let Some(paired) = paired {
                    if let Ok(paired_theme) = self.load_theme_for_profile(&paired, profile) {
                        state.active_theme = paired_theme.pack.manifest.id.clone();
                        loaded = paired_theme;
                    }
                }
            }
            if let (Some(appearance), false) = (persist, self.dry_run) {
                let appearance_file = self.paths.config_dir().join("appearance");
                self.platform.write_preserving_symlinks(
                    &appearance_file,
                    format!("{appearance}\n").as_bytes(),
                )?;
            }
        }
        if explicit_profile {
            let atmosphere_id = state
                .composition
                .atmosphere
                .clone()
                .unwrap_or_else(|| state.active_theme.clone());
            let atmosphere_pack = if atmosphere_id == loaded.pack.manifest.id {
                loaded.pack.clone()
            } else {
                self.library
                    .load_readonly_for_profile(&self.platform, &atmosphere_id, profile)?
                    .pack
            };
            let available = atmosphere_pack.available_profiles();
            if !available.contains(&profile) {
                return Err(self.unsupported_profile_error(
                    atmosphere_id.as_str(),
                    profile,
                    &available,
                ));
            }
        }
        let session_warn = args.session.then(|| {
            self.ui.lang().pick(
                "--session 暂未在当前终端实现，已回退为全局切换",
                "--session is not yet implemented for the active terminal; applying globally",
            )
        });
        let command = format!("use {}", state.active_theme);
        let (report, resolved) = self.apply_with_resolved(
            &loaded,
            state,
            profile,
            &command,
            args.only.as_deref(),
            false,
        )?;
        if self.json {
            self.emit_json(transaction_json(&report));
        } else {
            let fallback_note =
                resolved
                    .profile_fallback()
                    .map(|(requested, effective)| match self.ui.lang() {
                        Lang::Zh => format!(
                            "主题 `{}` 未声明 `{}` 档位，已自动使用 `{}`",
                            resolved.id,
                            requested.as_str(),
                            effective.as_str()
                        ),
                        Lang::En => format!(
                            "Theme '{}' does not declare profile '{}'; switched to '{}'",
                            resolved.id,
                            requested.as_str(),
                            effective.as_str()
                        ),
                    });
            let interactive_showcase = !self.dry_run
                && !report.render_only
                && !self.ui.quiet()
                && !report.has_blocking_targets()
                && std::io::stdout().is_terminal()
                && self.platform.env_var("KISEKI_NO_FETCH").as_deref() != Some("1");
            if interactive_showcase {
                // Clear only the visible viewport (`\x1b[2J\x1b[H`) so the user's
                // scrollback history is preserved (never emit `\x1b[3J`).
                print!("\x1b[2J\x1b[H");
                self.ui
                    .use_banner(&resolved, loaded.pack.manifest.subtitle_for(self.ui.lang()));
                let _ = self.exec_fastfetch_interactive();
            } else {
                self.ui.use_report(&report, &resolved, self.dry_run);
            }
            if let Some(warn) = session_warn {
                self.ui.warn(warn);
            }
            if let Some(note) = fallback_note.as_deref() {
                self.ui.info(note);
            }
            self.print_adapter_hints(&report);
        }
        check_apply_results(&report, self.ui.lang())
    }

    // --------------------------------------------------------------- agent
    fn detect_agent_adapters(&self) -> Vec<(String, &'static str, DetectionReport)> {
        let mut out = Vec::new();
        for adapter in self.registry.iter() {
            if adapter.kind() != AdapterKind::AgentTui {
                continue;
            }
            let report = adapter
                .detect(self.env(), &self.platform)
                .unwrap_or_else(|e| DetectionReport::not_installed(e.to_string()));
            out.push((adapter.id().to_string(), adapter.display_name(), report));
        }
        out
    }

    fn parse_agent_id_list(&self, raw: &str) -> Result<Vec<String>> {
        let known: Vec<&'static str> = self
            .registry
            .iter()
            .filter(|a| a.kind() == AdapterKind::AgentTui)
            .map(|a| a.id())
            .collect();
        let mut parsed = Vec::new();
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !known.contains(&trimmed) {
                let msg = match self.ui.lang() {
                    Lang::Zh => format!(
                        "未知的 Coding Agent 适配器 {trimmed:?}；可用值：{}",
                        known.join(", ")
                    ),
                    Lang::En => format!(
                        "unknown Coding Agent adapter {trimmed:?}; available: {}",
                        known.join(", ")
                    ),
                };
                return Err(KisekiError::other(msg));
            }
            if !parsed.iter().any(|existing: &String| existing == trimmed) {
                parsed.push(trimmed.to_string());
            }
        }
        Ok(parsed)
    }

    fn prompt_agent_targets(
        &self,
        theme_name: &str,
        swatch: kiseki_tui::ThemeSwatch,
        detected: &[(String, &'static str, DetectionReport)],
    ) -> Result<Option<Vec<String>>> {
        let lang = self.ui.lang();
        let saved = self.config.agent_targets.as_deref();
        let items: Vec<AgentTargetItem> = detected
            .iter()
            .map(|(id, name, report)| {
                let issue = if id == "agy" && report.installed {
                    kiseki_adapters::AgyAdapter::activation_issue(report, lang)
                } else {
                    None
                };
                let is_passthrough = self
                    .registry
                    .by_id(id)
                    .is_some_and(|a| a.tier() == IntegrationTier::Tier3AnsiPassthrough);
                let selected = match saved {
                    Some(list) => list.iter().any(|s| s == id),
                    None => report.installed && !is_passthrough && issue.is_none(),
                };
                let detail = report
                    .config_path
                    .as_deref()
                    .map(ui::shorten_home)
                    .unwrap_or_else(|| report.notes.first().cloned().unwrap_or_default());
                let note = issue
                    .unwrap_or_else(|| agent_capability_note(id, lang))
                    .to_owned();
                AgentTargetItem {
                    id: id.clone(),
                    name: (*name).to_string(),
                    installed: report.installed,
                    detail,
                    note,
                    selected,
                }
            })
            .collect();
        let title = match lang {
            Lang::Zh => format!("选择目标 Coding Agent — {theme_name}"),
            Lang::En => format!("Select Target Coding Agents — {theme_name}"),
        };
        kiseki_tui::run_agent_targets_picker(title, items, swatch, lang)
    }

    fn unhook_agent_adapters(
        &self,
        state: &State,
        removed: &[String],
        command: &str,
    ) -> Result<()> {
        if removed.is_empty() {
            return Ok(());
        }
        let mut plans = Vec::new();
        for id in removed {
            let Some(adapter) = self.registry.by_id(id) else {
                continue;
            };
            let detection = adapter.detect(self.env(), &self.platform)?;
            let plan = adapter.plan_unhook(&detection, &self.paths)?;
            if !plan.operations.is_empty() {
                plans.push(plan);
            }
        }
        if plans.is_empty() {
            return Ok(());
        }
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        let _ = manager.apply_unhooks(state, plans, command, self.dry_run)?;
        Ok(())
    }

    fn persist_agent_targets(
        &mut self,
        state: &State,
        chosen: &[String],
        command: &str,
    ) -> Result<Vec<String>> {
        let previous = self.config.agent_targets.clone().unwrap_or_default();
        let removed: Vec<String> = previous
            .iter()
            .filter(|id| !chosen.iter().any(|c| c == *id))
            .cloned()
            .collect();
        self.config.agent_targets = Some(chosen.to_vec());
        self.save_config()?;
        if !removed.is_empty() {
            self.unhook_agent_adapters(state, &removed, &format!("{command} (unhook)"))?;
        }
        Ok(removed)
    }

    fn apply_agent_slot(
        &mut self,
        state_after: State,
        agent_loaded: &kiseki_pkg::LoadedTheme,
        command: &str,
        cli_only: Option<&str>,
        force_select: bool,
    ) -> Result<Option<(TransactionReport, ResolvedTheme, Vec<String>)>> {
        let state_before = self.state_or_initial();
        let agent_resolved = self.resolve_agent_theme(&state_after, None, None)?;

        let targets = if let Some(raw_only) = cli_only {
            self.parse_agent_id_list(raw_only)?
        } else if (force_select || self.config.agent_targets.is_none())
            && !self.json
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal()
        {
            let detected = self.detect_agent_adapters();
            let swatch = ui::swatch_from_resolved(&agent_resolved);
            let Some(chosen) =
                self.prompt_agent_targets(&agent_loaded.pack.manifest.name, swatch, &detected)?
            else {
                return Ok(None);
            };
            self.persist_agent_targets(&state_before, &chosen, command)?;
            chosen
        } else if let Some(saved) = self.config.agent_targets.clone() {
            if !self.json && !self.ui.quiet() {
                let newly_detected: Vec<String> =
                    self.detect_agent_adapters()
                        .into_iter()
                        .filter(|(id, _, rep)| {
                            rep.installed
                                && (id != "agy"
                                    || kiseki_adapters::AgyAdapter::activation_issue(
                                        rep,
                                        self.ui.lang(),
                                    )
                                    .is_none())
                                && !saved.iter().any(|s| s == id)
                                && self.registry.by_id(id).is_some_and(|a| {
                                    a.tier() != IntegrationTier::Tier3AnsiPassthrough
                                })
                        })
                        .map(|(id, _, _)| id)
                        .collect();
                if !newly_detected.is_empty() {
                    let list = newly_detected.join(", ");
                    let msg = match self.ui.lang() {
                        Lang::Zh => format!(
                            "检测到新安装的 Coding Agent：{list}（运行 `kiseki agent targets` 可勾选加入）"
                        ),
                        Lang::En => format!(
                            "Newly detected Coding Agent(s): {list} (run `kiseki agent targets` to include them)"
                        ),
                    };
                    self.ui.info(&msg);
                }
            }
            saved
        } else {
            if !self.json && !self.render_only && !self.dry_run {
                self.ui.warn(self.ui.lang().pick(
                    "尚未配置目标 Coding Agent，本次仅更新 generated/agents/*；请在交互终端运行 `kiseki agent targets` 或传入 `--only claude-code,opencode,codex`",
                    "No Coding Agent targets configured yet; updated generated/agents/* only. Run `kiseki agent targets` in a TTY or pass `--only claude-code,opencode,codex`",
                ));
            }
            Vec::new()
        };

        let (report, resolved) = self.sync_agent_slot_with_resolved(
            state_before,
            state_after,
            agent_resolved,
            command,
            &targets,
        )?;
        Ok(Some((report, resolved, targets)))
    }

    fn sync_agent_slot(
        &mut self,
        state_after: State,
        command: &str,
        targets: &[String],
    ) -> Result<(TransactionReport, ResolvedTheme)> {
        let state_before = self.state_or_initial();
        let agent_resolved = self.resolve_agent_theme(&state_after, None, None)?;
        self.sync_agent_slot_with_resolved(
            state_before,
            state_after,
            agent_resolved,
            command,
            targets,
        )
    }

    fn sync_agent_slot_with_resolved(
        &mut self,
        state_before: State,
        state_after: State,
        agent_resolved: ResolvedTheme,
        command: &str,
        targets: &[String],
    ) -> Result<(TransactionReport, ResolvedTheme)> {
        let term_profile = state_after.rendering.profile;
        let term_loaded = self.load_theme_for_profile(&state_after.active_theme, term_profile)?;
        let term_comp = self.composition(&state_after);
        let term_donors =
            self.load_composition_donors(&term_comp, term_profile, Some(&term_loaded))?;
        let term_resolved =
            self.resolve_with_donors(&term_loaded, &state_after, term_profile, &term_donors)?;
        let output = self.compile_theme_with_donors_and_agent(
            &term_loaded,
            &term_resolved,
            Some(&agent_resolved),
            &state_after,
            &term_donors,
            true,
        )?;
        let mut effective_only = targets.to_vec();
        if self.config.agent_terminal_profile {
            for term_id in ["windows-terminal", "iterm2"] {
                if !effective_only.iter().any(|id| id == term_id) {
                    effective_only.push(term_id.to_string());
                }
            }
        }
        let options = TransactionOptions {
            command: command.to_string(),
            render_only: self.render_only,
            dry_run: self.dry_run,
            only: effective_only,
            explicit_only: true,
            agent_targets: targets.to_vec(),
            agent_terminal_profile: self.config.agent_terminal_profile,
            agent_hud: self.config.agent_hud,
            aliases: self.config.shell_aliases,
            prompt_policy: self.config.prompt_policy,
            allow_create_host_files: true,
            require_all_targets: false,
            lock_timeout: kiseki_platform::LOCK_TIMEOUT,
            durability: self.config.durability,
        };
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        let report = manager.apply(kiseki_tx::ApplyRequest {
            theme: &agent_resolved,
            artifacts: &output.artifacts,
            state_before,
            state_after,
            env: self.env(),
            options,
        })?;
        if !self.dry_run {
            self.state = Some(report.state.clone());
        }
        Ok((report, agent_resolved))
    }

    fn agent(&mut self, args: AgentArgs) -> Result<()> {
        let lang = self.ui.lang();
        if self.render_only
            && matches!(
                args.command,
                AgentCommand::Enter { .. } | AgentCommand::Leave { .. }
            )
        {
            if self.json {
                self.emit_json(json!({ "action": "noop", "reason": "render-only" }));
            }
            return Ok(());
        }
        match args.command {
            AgentCommand::Targets(target_args) => {
                let detected = self.detect_agent_adapters();
                let state = self.state_or_initial();
                let chosen_opt = if let Some(raw_set) = target_args.set.as_deref() {
                    let trimmed = raw_set.trim();
                    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
                        Some(Vec::new())
                    } else {
                        Some(self.parse_agent_id_list(trimmed)?)
                    }
                } else if !self.json
                    && std::io::stdin().is_terminal()
                    && std::io::stdout().is_terminal()
                {
                    let swatch = self
                        .resolve_agent_theme(&state, None, None)
                        .map(|t| ui::swatch_from_resolved(&t))
                        .unwrap_or_default();
                    let label = state.agent.effective_theme(&state.active_theme).as_str();
                    match self.prompt_agent_targets(label, swatch, &detected)? {
                        Some(chosen) => Some(chosen),
                        None => {
                            self.ui.info(lang.pick(
                                "已取消，未修改 Coding Agent 目标",
                                "Cancelled; Coding Agent targets unchanged",
                            ));
                            return Ok(());
                        }
                    }
                } else {
                    None
                };

                let detected_pairs: Vec<(String, DetectionReport)> = detected
                    .iter()
                    .map(|(id, _, rep)| (id.clone(), rep.clone()))
                    .collect();

                let Some(chosen) = chosen_opt else {
                    if self.json {
                        self.emit_json(json!({
                            "agentTargets": self.config.agent_targets,
                            "detected": detected.iter().map(|(id, name, rep)| json!({
                                "id": id,
                                "name": name,
                                "installed": rep.installed,
                                "path": rep.config_path,
                                "notes": rep.notes,
                            })).collect::<Vec<_>>(),
                        }));
                    } else {
                        self.ui.agent_targets_status(
                            self.config.agent_targets.as_deref(),
                            &detected_pairs,
                            false,
                        );
                    }
                    return Ok(());
                };

                let removed = self.persist_agent_targets(&state, &chosen, "agent targets")?;
                let (report, resolved) = self.sync_agent_slot(state, "agent targets", &chosen)?;
                if self.json {
                    self.emit_json(json!({
                        "agentTargets": chosen,
                        "unhooked": removed,
                        "agentTheme": theme_json(&resolved),
                        "transaction": transaction_json(&report),
                    }));
                } else {
                    self.ui.agent_targets_status(
                        self.config.agent_targets.as_deref(),
                        &detected_pairs,
                        true,
                    );
                    if !removed.is_empty() {
                        let msg = match lang {
                            Lang::Zh => {
                                format!("已移除取消勾选的 Agent 主题文件：{}", removed.join(", "))
                            }
                            Lang::En => format!(
                                "Removed theme drop-in files for unchecked agents: {}",
                                removed.join(", ")
                            ),
                        };
                        self.ui.info(&msg);
                    }
                    self.ui.print_reloads(&report);
                }
            }
            AgentCommand::Surface { mode } => {
                let parsed: AgentSurfaceMode = mode.parse()?;
                let mut state = self.state_or_initial();
                state.agent.surface_mode = parsed;
                let targets = self.config.agent_targets.clone().unwrap_or_default();
                let (report, resolved) = self.sync_agent_slot(
                    state,
                    &format!("agent surface {}", parsed.as_str()),
                    &targets,
                )?;
                if self.json {
                    self.emit_json(json!({
                        "surfaceMode": parsed.as_str(),
                        "effectiveSurface": resolved.effective_agent_surface.as_str(),
                        "agentTargets": targets,
                        "transaction": transaction_json(&report),
                    }));
                } else {
                    let msg = match lang {
                        Lang::Zh => format!(
                            "Coding Agent 表面模式已切换为 {}（实际生效：{}）",
                            ui::surface_mode_label_for(parsed, lang),
                            resolved.effective_agent_surface.as_str()
                        ),
                        Lang::En => format!(
                            "Coding Agent surface mode set to {} (effective: {})",
                            ui::surface_mode_label_for(parsed, lang),
                            resolved.effective_agent_surface.as_str()
                        ),
                    };
                    self.ui.success(&msg);
                    self.ui.print_reloads(&report);
                }
            }
            AgentCommand::Follow => {
                let mut state = self.state_or_initial();
                state.agent.set_follow();
                let targets = self.config.agent_targets.clone().unwrap_or_default();
                let (report, resolved) = self.sync_agent_slot(state, "agent follow", &targets)?;
                if self.json {
                    self.emit_json(json!({
                        "mode": "follow",
                        "activeTheme": resolved.id,
                        "agentTargets": targets,
                        "transaction": transaction_json(&report),
                    }));
                } else {
                    let msg = match lang {
                        Lang::Zh => {
                            format!("Coding Agent 已恢复跟随当前终端主题（{}）", resolved.id)
                        }
                        Lang::En => format!(
                            "Coding Agent slot now follows the active terminal theme ({})",
                            resolved.id
                        ),
                    };
                    self.ui.success(&msg);
                    self.ui.print_reloads(&report);
                }
            }
            AgentCommand::Profile { action } => {
                let mode = action
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_else(|| "status".to_string());
                let gen_dir = self.paths.generated_dir();
                let profile_paths = json!({
                    "windowsTerminal": gen_dir.join(kiseki_compiler::artifact_names::AGENTS_WT_PROFILE_JSON),
                    "iterm2": gen_dir.join(kiseki_compiler::artifact_names::AGENTS_ITERM2_PROFILE_JSON),
                    "wezterm": gen_dir.join(kiseki_compiler::artifact_names::AGENTS_WEZTERM_LUA),
                    "kitty": gen_dir.join(kiseki_compiler::artifact_names::AGENTS_KITTY_CONF),
                });
                match mode.as_str() {
                    "status" => {
                        if self.json {
                            self.emit_json(json!({
                                "enabled": self.config.agent_terminal_profile,
                                "artifacts": profile_paths,
                            }));
                        } else {
                            self.ui.header(lang.pick(
                                "同屏独立 Kiseki Agent 终端 Profile",
                                "Side-by-Side `Kiseki Agent` Terminal Profile",
                            ));
                            self.ui.kv(
                                lang.pick("托管状态", "Managed Status"),
                                if self.config.agent_terminal_profile {
                                    lang.pick(
                                        "已开启（自动同步 Windows Terminal / iTerm2）",
                                        "enabled (synced to Windows Terminal / iTerm2)",
                                    )
                                } else {
                                    lang.pick(
                                        "关闭（运行 `kiseki agent profile on` 开启）",
                                        "disabled (run `kiseki agent profile on` to enable)",
                                    )
                                },
                            );
                            self.ui.kv(
                                "Kitty",
                                &gen_dir
                                    .join(kiseki_compiler::artifact_names::AGENTS_KITTY_CONF)
                                    .display()
                                    .to_string(),
                            );
                            self.ui.kv(
                                "WezTerm",
                                &gen_dir
                                    .join(kiseki_compiler::artifact_names::AGENTS_WEZTERM_LUA)
                                    .display()
                                    .to_string(),
                            );
                            self.ui.kv(
                                "iTerm2",
                                &gen_dir
                                    .join(
                                        kiseki_compiler::artifact_names::AGENTS_ITERM2_PROFILE_JSON,
                                    )
                                    .display()
                                    .to_string(),
                            );
                            self.ui.kv(
                                "Windows Terminal",
                                &gen_dir
                                    .join(kiseki_compiler::artifact_names::AGENTS_WT_PROFILE_JSON)
                                    .display()
                                    .to_string(),
                            );
                        }
                    }
                    "on" | "enable" | "true" | "off" | "disable" | "false" => {
                        let enable = matches!(mode.as_str(), "on" | "enable" | "true");
                        self.config.agent_terminal_profile = enable;
                        self.save_config()?;
                        let state = self.state_or_initial();
                        let targets = vec!["windows-terminal".to_string(), "iterm2".to_string()];
                        let (report, resolved) = self.sync_agent_slot(
                            state,
                            if enable {
                                "agent profile on"
                            } else {
                                "agent profile off"
                            },
                            &targets,
                        )?;
                        if self.json {
                            self.emit_json(json!({
                                "enabled": enable,
                                "agentTheme": theme_json(&resolved),
                                "artifacts": profile_paths,
                                "transaction": transaction_json(&report),
                            }));
                        } else {
                            let msg = if enable {
                                lang.pick(
                                    "已开启同屏 `Kiseki Agent` 终端 Profile（Windows Terminal / iTerm2 已同步；Kitty/WezTerm 可直接引用 generated/agents/）",
                                    "Enabled side-by-side `Kiseki Agent` terminal profile (Windows Terminal / iTerm2 synced; Kitty/WezTerm available under generated/agents/)",
                                )
                            } else {
                                lang.pick(
                                    "已关闭同屏 `Kiseki Agent` 终端 Profile，并已从宿主终端安全移除",
                                    "Disabled side-by-side `Kiseki Agent` terminal profile and cleanly removed it from host terminals",
                                )
                            };
                            self.ui.success(msg);
                            self.ui.print_reloads(&report);
                        }
                    }
                    other => {
                        return Err(KisekiError::other(format!(
                            "invalid `agent profile` action {other:?}; expected on, off, or status"
                        )));
                    }
                }
            }
            AgentCommand::Switch { action } => {
                let mode = action
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_else(|| "status".to_string());
                let state = self.state_or_initial();
                let targets = self.config.agent_targets.clone().unwrap_or_default();
                let live_sessions = agent_switch::active_live_sessions(&self.platform, &self.paths);
                match mode.as_str() {
                    "status" => {
                        if self.json {
                            self.emit_json(json!({
                                "enabled": self.config.agent_auto_switch,
                                "agentTargets": targets,
                                "terminalTheme": state.active_theme,
                                "agentMode": state.agent.mode.as_str(),
                                "agentTheme": state.agent.effective_theme(&state.active_theme),
                                "activeSessions": live_sessions,
                            }));
                        } else {
                            self.ui.header(lang.pick(
                                "Coding Agent 就地自动切换终端主题",
                                "Coding Agent In-Place Terminal Auto-Switch",
                            ));
                            self.ui.kv(
                                lang.pick("自动切换", "Auto-Switch"),
                                if self.config.agent_auto_switch {
                                    lang.pick("已开启（启动目标 Agent 时当前终端就地切至 Agent 主题，退出自动恢复）", "enabled (morphs terminal in place when entering opted-in agent, restores on exit)")
                                } else {
                                    lang.pick("关闭（运行 `kiseki agent switch on` 开启）", "disabled (run `kiseki agent switch on` to enable)")
                                },
                            );
                            self.ui.kv(
                                lang.pick("终端主题", "Terminal Theme"),
                                state.active_theme.as_str(),
                            );
                            self.ui.kv(
                                lang.pick("Agent 主题", "Agent Theme"),
                                &format!(
                                    "{} ({})",
                                    state.agent.effective_theme(&state.active_theme),
                                    state.agent.mode.as_str()
                                ),
                            );
                            self.ui.kv(
                                lang.pick("托管目标", "Wrapped Targets"),
                                &if targets.is_empty() {
                                    lang.pick(
                                        "无（请先运行 `kiseki agent targets`）",
                                        "none (run `kiseki agent targets`)",
                                    )
                                    .to_string()
                                } else {
                                    targets.join(", ")
                                },
                            );
                            self.ui.kv(
                                lang.pick("活跃会话", "Active Sessions"),
                                &live_sessions.len().to_string(),
                            );
                        }
                    }
                    "on" | "enable" | "true" | "off" | "disable" | "false" => {
                        let enable = matches!(mode.as_str(), "on" | "enable" | "true");
                        self.config.agent_auto_switch = enable;
                        self.save_config()?;
                        if !enable && !self.dry_run && !self.render_only {
                            let _ = agent_switch::leave_session(
                                &self.platform,
                                &self.paths,
                                &self.config,
                                &state,
                                None,
                                false,
                            );
                        }
                        let (report, resolved) = self.sync_agent_slot(
                            state.clone(),
                            if enable {
                                "agent switch on"
                            } else {
                                "agent switch off"
                            },
                            &targets,
                        )?;
                        if self.json {
                            self.emit_json(json!({
                                "enabled": enable,
                                "agentTargets": targets,
                                "terminalTheme": state.active_theme,
                                "agentTheme": theme_json(&resolved),
                                "transaction": transaction_json(&report),
                            }));
                        } else {
                            let msg = if enable {
                                lang.pick(
                                    "已开启 Coding Agent 就地自动切换（已更新 env.* 并递增 state.gen，当前终端下一次提示符自动生效）",
                                    "Enabled in-place Coding Agent auto-switch (updated env.* & bumped state.gen; active on your next shell prompt)",
                                )
                            } else {
                                lang.pick(
                                    "已关闭 Coding Agent 就地自动切换（Shell 包装函数将在下一次提示符自动清理）",
                                    "Disabled in-place Coding Agent auto-switch (shell wrappers will be removed on your next prompt)",
                                )
                            };
                            self.ui.success(msg);
                            if enable && targets.is_empty() {
                                self.ui.warn(lang.pick(
                                    "尚未勾选任何目标 Coding Agent，请运行 `kiseki agent targets` 勾选（例如 pi）",
                                    "No Coding Agent targets selected yet; run `kiseki agent targets` (for example `pi`)",
                                ));
                            }
                            self.ui.print_reloads(&report);
                        }
                    }
                    other => {
                        return Err(KisekiError::other(format!(
                            "invalid `agent switch` action {other:?}; expected on, off, or status"
                        )));
                    }
                }
            }
            AgentCommand::Hud { action } => {
                let mode = action
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_else(|| "status".to_string());
                let pi_hud_artifact = self
                    .paths
                    .generated(kiseki_compiler::artifact_names::AGENTS_PI_HUD_TS);
                let pi_hud_meta = self
                    .paths
                    .generated(kiseki_compiler::artifact_names::AGENTS_PI_HUD_JSON);
                let pi_ext_path = self
                    .registry
                    .by_id("pi")
                    .and_then(|a| a.detect(self.env(), &self.platform).ok())
                    .and_then(|d| d.extra_config_paths.into_iter().next().map(|(p, _)| p));
                match mode.as_str() {
                    "status" => {
                        if self.json {
                            self.emit_json(json!({
                                "enabled": self.config.agent_hud,
                                "extensionPath": pi_ext_path,
                                "generatedExtension": pi_hud_artifact,
                                "generatedMetadata": pi_hud_meta,
                            }));
                        } else {
                            self.ui.header(lang.pick(
                                "Pi Coding Agent 透明 8-Bit HUD 扩展",
                                "Pi Coding Agent Transparent 8-Bit HUD Extension",
                            ));
                            self.ui.kv(
                                lang.pick("HUD 状态", "HUD Status"),
                                if self.config.agent_hud {
                                    lang.pick(
                                        "已开启（Pi 内可用 `/kiseki-hud` 随时切换）",
                                        "enabled (toggle inside Pi with `/kiseki-hud`)",
                                    )
                                } else {
                                    lang.pick(
                                        "关闭（运行 `kiseki agent hud on` 开启）",
                                        "disabled (run `kiseki agent hud on` to enable)",
                                    )
                                },
                            );
                            if let Some(ext) = pi_ext_path.as_ref() {
                                self.ui.kv(
                                    lang.pick("Pi 扩展路径", "Pi Extension"),
                                    &ext.display().to_string(),
                                );
                            }
                            self.ui.kv(
                                lang.pick("元数据", "Metadata"),
                                &pi_hud_meta.display().to_string(),
                            );
                        }
                    }
                    "on" | "enable" | "true" | "off" | "disable" | "false" => {
                        let enable = matches!(mode.as_str(), "on" | "enable" | "true");
                        self.config.agent_hud = enable;
                        self.save_config()?;
                        let state = self.state_or_initial();
                        let mut targets = self.config.agent_targets.clone().unwrap_or_default();
                        if !targets.iter().any(|t| t == "pi") {
                            targets.push("pi".to_string());
                        }
                        let (report, resolved) = self.sync_agent_slot(
                            state,
                            if enable {
                                "agent hud on"
                            } else {
                                "agent hud off"
                            },
                            &targets,
                        )?;
                        if self.json {
                            self.emit_json(json!({
                                "enabled": enable,
                                "extensionPath": pi_ext_path,
                                "agentTheme": theme_json(&resolved),
                                "transaction": transaction_json(&report),
                            }));
                        } else {
                            let msg = if enable {
                                lang.pick(
                                    "已开启 Pi 透明 8-Bit HUD 扩展（~/.pi/agent/extensions/kiseki-hud.ts 已同步，Pi 中运行 /reload 或重进即可生效）",
                                    "Enabled Pi transparent 8-Bit HUD extension (~/.pi/agent/extensions/kiseki-hud.ts synced; run /reload or restart Pi)",
                                )
                            } else {
                                lang.pick(
                                    "已关闭 Pi 透明 8-Bit HUD 扩展并安全移除扩展文件",
                                    "Disabled Pi transparent 8-Bit HUD extension and removed the extension file",
                                )
                            };
                            self.ui.success(msg);
                            self.ui.print_reloads(&report);
                        }
                    }
                    other => {
                        return Err(KisekiError::other(format!(
                            "invalid `agent hud` action {other:?}; expected on, off, or status"
                        )));
                    }
                }
            }
            AgentCommand::SessionPids => {
                unreachable!("session-pids is dispatched before host detection")
            }
            AgentCommand::Enter { agent, pid } => {
                let state = self.state_or_initial();
                let agent_name = agent.as_deref().unwrap_or("agent");
                let owner_pid = pid.unwrap_or_else(std::process::id);
                // Ensure pre-compiled agent visuals exist if switching for the first time.
                if state.agent.mode == AgentSlotMode::Independent
                    && state.agent.effective_theme(&state.active_theme) != &state.active_theme
                    && (!self.platform.exists(
                        &self
                            .paths
                            .generated(kiseki_compiler::artifact_names::AGENTS_WT_VISUAL),
                    ) || !self.platform.exists(
                        &self
                            .paths
                            .generated(kiseki_compiler::artifact_names::AGENTS_GHOSTTY_CONF),
                    ))
                    && !self.dry_run
                {
                    let targets = self.config.agent_targets.clone().unwrap_or_default();
                    let _ = self.sync_agent_slot(state.clone(), "agent enter (warmup)", &targets);
                }
                let outcome = agent_switch::enter_session(
                    &self.platform,
                    &self.paths,
                    &self.config,
                    &state,
                    agent_name,
                    owner_pid,
                    self.dry_run,
                )?;
                if self.json {
                    self.emit_json(match outcome {
                        agent_switch::SwitchOutcome::NoOp { reason } => {
                            json!({ "action": "noop", "reason": reason })
                        }
                        agent_switch::SwitchOutcome::SwitchedToAgent {
                            theme_id,
                            active_sessions,
                            terminal_updated,
                        } => json!({
                            "action": "switched-to-agent",
                            "themeId": theme_id,
                            "activeSessions": active_sessions,
                            "terminalUpdated": terminal_updated,
                        }),
                        agent_switch::SwitchOutcome::KeptAgent { active_sessions } => json!({
                            "action": "kept-agent",
                            "activeSessions": active_sessions,
                        }),
                        agent_switch::SwitchOutcome::RestoredTerminal {
                            theme_id,
                            terminal_updated,
                        } => json!({
                            "action": "restored-terminal",
                            "themeId": theme_id,
                            "terminalUpdated": terminal_updated,
                        }),
                    });
                }
            }
            AgentCommand::Leave { pid, prune } => {
                let state = self.state_or_initial();
                let target_pid = if prune { None } else { pid };
                let outcome = agent_switch::leave_session(
                    &self.platform,
                    &self.paths,
                    &self.config,
                    &state,
                    target_pid,
                    self.dry_run,
                )?;
                if self.json {
                    self.emit_json(match outcome {
                        agent_switch::SwitchOutcome::NoOp { reason } => {
                            json!({ "action": "noop", "reason": reason })
                        }
                        agent_switch::SwitchOutcome::KeptAgent { active_sessions } => json!({
                            "action": "kept-agent",
                            "activeSessions": active_sessions,
                        }),
                        agent_switch::SwitchOutcome::RestoredTerminal {
                            theme_id,
                            terminal_updated,
                        } => json!({
                            "action": "restored-terminal",
                            "themeId": theme_id,
                            "terminalUpdated": terminal_updated,
                        }),
                        agent_switch::SwitchOutcome::SwitchedToAgent {
                            theme_id,
                            active_sessions,
                            terminal_updated,
                        } => json!({
                            "action": "switched-to-agent",
                            "themeId": theme_id,
                            "activeSessions": active_sessions,
                            "terminalUpdated": terminal_updated,
                        }),
                    });
                }
            }
        }
        Ok(())
    }

    fn gallery_client(&self) -> GalleryClient {
        let mut cfg: GalleryConfig = self.config.gallery.clone();
        if let Some(override_src) = self
            .platform
            .env_var("KISEKI_GALLERY_SOURCE")
            .filter(|v| !v.trim().is_empty())
        {
            cfg.sources = override_src
                .split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect();
        }
        GalleryClient::from_config(&cfg, self.paths.gallery_cache_dir())
    }

    fn pick(&mut self, args: PickArgs) -> Result<()> {
        let initial_filter = if args.terminal {
            PickerCategoryFilter::Terminal
        } else if args.agent {
            PickerCategoryFilter::Agent
        } else {
            PickerCategoryFilter::All
        };
        let entries = self.library.list(&self.platform)?;
        let installed_ids: BTreeSet<String> = entries
            .iter()
            .map(|entry| entry.id.as_str().to_string())
            .collect();
        let active = self.state.as_ref().map(|state| {
            if initial_filter == PickerCategoryFilter::Agent
                && state.agent.mode == AgentSlotMode::Independent
            {
                state
                    .agent
                    .effective_theme(&state.active_theme)
                    .as_str()
                    .to_string()
            } else {
                state.active_theme.as_str().to_string()
            }
        });
        let items = self.build_picker_items(&entries);
        let client = self.gallery_client();
        let preview_client = self.gallery_client();
        let preview_library = ThemeLibrary::open(&self.platform, &self.config.theme_dirs);
        let preview_fetcher: PreviewImageFetcher =
            std::sync::Arc::new(move |source: &PreviewImageSource| match source {
                PreviewImageSource::LocalTheme(id) => ThemeId::parse_normalized(id)
                    .ok()
                    .and_then(|tid| preview_library.preview_image_bytes(&tid)),
                PreviewImageSource::GalleryThumb { cache_key, url } => {
                    preview_client.fetch_thumbnail_bytes(cache_key, url).ok()
                }
            });
        let installed_for_loader = installed_ids.clone();
        let lang = self.ui.lang();
        let alt_lang = lang.pick(Lang::En, Lang::Zh);
        let preview_cache_dir = (!self.dry_run).then(|| self.paths.cache_dir().join("previews"));
        let action = kiseki_tui::run_picker_with_gallery_and_preview_cache(
            items,
            active.as_deref(),
            initial_filter,
            lang,
            move || {
                let loaded = client.load_index(false)?;
                let mapped = loaded
                    .index
                    .themes
                    .into_iter()
                    .map(|theme| {
                        let author = theme
                            .authors
                            .first()
                            .map(|a| a.name.clone())
                            .unwrap_or_default();
                        let swatch = ui::swatch_from_gallery_palette(&theme.preview.palette);
                        let display_name = theme.name_for(lang).to_string();
                        let alt_name = theme.name_for(alt_lang);
                        let name_alt = (!alt_name.is_empty() && alt_name != display_name)
                            .then(|| alt_name.to_string());
                        let subtitle = theme.subtitle_for(lang).to_string();
                        let alt = theme.subtitle_for(alt_lang);
                        let subtitle_alt =
                            (!alt.is_empty() && alt != subtitle).then(|| alt.to_string());
                        let canonical_id = theme.canonical_id();
                        let installed = installed_for_loader.contains(&canonical_id)
                            || (theme.owner_slug().is_none()
                                && installed_for_loader.contains(&theme.id));
                        GalleryPickerItem {
                            installed,
                            id: canonical_id,
                            name: display_name,
                            name_alt,
                            subtitle,
                            subtitle_alt,
                            appearance: theme.appearance,
                            category: theme.category,
                            tuned_for: theme.tuned_for,
                            version: theme.version,
                            author,
                            license: theme.license,
                            repo: theme.repo,
                            stars: theme.metrics.stars,
                            downloads: theme.metrics.downloads,
                            trending_milli: (theme.metrics.trending_score.max(0.0) * 1000.0).round()
                                as u64,
                            updated_at: theme.updated_at,
                            has_wallpaper: theme.capabilities.has_wallpaper,
                            has_shader: theme.capabilities.has_shader,
                            wcag_grade: theme.capabilities.wcag_grade,
                            thumb_url: theme.preview.thumb_url,
                            swatch,
                        }
                    })
                    .collect();
                Ok(mapped)
            },
            Some(preview_fetcher),
            preview_cache_dir,
        )?;

        let explicit_target = if args.agent {
            Some("agent".to_string())
        } else if args.terminal {
            Some("terminal".to_string())
        } else {
            None
        };
        let needs_initial_agent_targets = self.config.agent_targets.is_none();

        match action {
            PickerAction::Select(id) => {
                let category = self
                    .theme_id(&id)
                    .ok()
                    .and_then(|tid| self.library.load_pack_readonly(&tid).ok())
                    .map(|pack| pack.manifest.category)
                    .unwrap_or(ThemeCategory::Terminal);
                let select = explicit_target.as_deref() != Some("terminal")
                    && category != ThemeCategory::Terminal
                    && needs_initial_agent_targets;
                let args = UseArgs {
                    theme: id,
                    target: explicit_target,
                    select,
                    surface: None,
                    profile: None,
                    appearance: None,
                    session: false,
                    only: None,
                };
                self.use_theme(args)
            }
            PickerAction::InstallGallery(id) => {
                let mut resolved_id = id.clone();
                if !installed_ids.contains(&id) {
                    if !self.json {
                        let msg = match lang {
                            Lang::Zh => format!("正在从 Kiseki Gallery 安装社区主题 `{id}`..."),
                            Lang::En => {
                                format!("Installing community theme `{id}` from Kiseki Gallery...")
                            }
                        };
                        self.ui.info(&msg);
                    }
                    let client = self.gallery_client();
                    let report = client.install_target(
                        &self.platform,
                        &id,
                        true,
                        false,
                        true,
                        self.dry_run,
                    )?;
                    if !self.json && !self.dry_run {
                        let msg = match lang {
                            Lang::Zh => format!(
                                "已安装 `{}`（{} 个文件，{:.1} KiB）",
                                report.id,
                                report.file_count,
                                report.total_bytes as f64 / 1024.0
                            ),
                            Lang::En => format!(
                                "Installed `{}` ({} files, {:.1} KiB)",
                                report.id,
                                report.file_count,
                                report.total_bytes as f64 / 1024.0
                            ),
                        };
                        self.ui.success(&msg);
                    }
                    if self.dry_run {
                        return Ok(());
                    }
                    resolved_id = report.id.clone();
                    self.maybe_auto_install_fonts_for_theme(&report.id, false);
                }
                let category = self
                    .theme_id(&resolved_id)
                    .ok()
                    .and_then(|tid| self.library.load_pack_readonly(&tid).ok())
                    .map(|pack| pack.manifest.category)
                    .unwrap_or(ThemeCategory::Terminal);
                let select = explicit_target.as_deref() != Some("terminal")
                    && category != ThemeCategory::Terminal
                    && needs_initial_agent_targets;
                let args = UseArgs {
                    theme: resolved_id,
                    target: explicit_target,
                    select,
                    surface: None,
                    profile: None,
                    appearance: None,
                    session: false,
                    only: None,
                };
                self.use_theme(args)
            }
            _ => {
                if self.json {
                    self.emit_json(json!({ "cancelled": true }));
                } else {
                    self.ui.info(lang.pick(
                        "已取消，未修改当前主题",
                        "Cancelled; active theme unchanged",
                    ));
                }
                Ok(())
            }
        }
    }

    fn compose(&mut self, args: ComposeArgs) -> Result<()> {
        let mut state = self.state_or_initial();
        let profile = state.rendering.profile;
        if args.reset {
            state.composition.clear();
        }
        for (slot, raw) in [
            ("palette", args.palette.as_deref()),
            ("syntax", args.syntax.as_deref()),
            ("atmosphere", args.atmosphere.as_deref()),
            ("typography", args.typography.as_deref()),
            ("overrides", args.overrides.as_deref()),
        ] {
            let Some(raw) = raw else { continue };
            let id = self.theme_id(raw)?;
            self.load_theme_for_profile(&id, profile)?;
            match slot {
                "palette" => state.composition.palette = Some(id),
                "syntax" => state.composition.syntax = Some(id),
                "atmosphere" => state.composition.atmosphere = Some(id),
                "typography" => state.composition.typography = Some(id),
                "overrides" => state.composition.overrides = Some(id),
                _ => {}
            }
        }
        if let Some(prompt) = args.prompt.as_deref() {
            match prompt {
                "palette-only" | "palette" => {
                    self.config.prompt_policy = PromptPolicy::PaletteOnly;
                    self.save_config()?;
                }
                "none" | "disabled" | "off" => {
                    self.config.prompt_policy = PromptPolicy::Disabled;
                    self.save_config()?;
                }
                other => {
                    let id = self.theme_id(other)?;
                    self.load_theme_for_profile(&id, profile)?;
                    state.composition.overrides = Some(id);
                }
            }
        }

        let id = state.active_theme.clone();
        let loaded = self.load_theme_for_profile(&id, profile)?;
        let report = self.apply(&loaded, state.clone(), profile, "compose", None, false)?;
        if self.json {
            self.emit_json(json!({
                "composition": composition_json(&report.state),
                "transaction": transaction_json(&report),
            }));
        } else {
            self.ui.compose(&report.state);
            if report.has_blocking_targets() {
                self.ui.partial_apply(&report);
            }
        }
        check_apply_results(&report, self.ui.lang())
    }

    fn profile_command(&mut self, profile: Option<String>) -> Result<()> {
        let mut state = self.state_or_initial();
        let active_id = state.active_theme.clone();
        let Some(raw) = profile else {
            let current = self.resolve_profile(None)?;
            let loaded =
                self.library
                    .load_readonly_for_profile(&self.platform, &active_id, current)?;
            let resolved = self.resolve(&loaded, &state, current)?;
            let available: Vec<&str> = resolved
                .available_profiles()
                .into_iter()
                .map(RenderingProfile::as_str)
                .collect();
            let declared: Vec<&str> = resolved
                .declared_shader_profiles
                .iter()
                .map(|p| p.as_str())
                .collect();
            if self.json {
                self.emit_json(json!({
                    "theme": resolved.id.as_str(),
                    "profile": resolved.profile.as_str(),
                    "requestedProfile": resolved.requested_profile.as_str(),
                    "defaultProfile": resolved.default_profile.as_str(),
                    "declaredShaderProfiles": declared,
                    "availableProfiles": available,
                }));
            } else {
                self.ui.profile_overview(
                    resolved.id.as_str(),
                    resolved.name_for(self.ui.lang()),
                    &resolved,
                    true,
                );
            }
            return Ok(());
        };
        let profile: RenderingProfile = raw.parse()?;
        let loaded = self.load_theme_for_profile(&active_id, profile)?;
        let preview_resolved = self.resolve(&loaded, &state, profile)?;
        let available = preview_resolved.available_profiles();
        if !available.contains(&profile) {
            let owner = state
                .composition
                .atmosphere
                .as_ref()
                .map(ThemeId::as_str)
                .unwrap_or(active_id.as_str());
            return Err(self.unsupported_profile_error(owner, profile, &available));
        }
        state.rendering.profile = profile;
        let report = self.apply(
            &loaded,
            state,
            profile,
            &format!("profile {profile}"),
            None,
            false,
        )?;
        let lang = self.ui.lang();
        let label = match lang {
            Lang::Zh => format!("渲染档位：{}", ui::profile_label_for(profile, lang)),
            Lang::En => format!("Render profile: {}", ui::profile_label_for(profile, lang)),
        };
        self.after_simple(&report, &label)
    }

    fn live(&mut self, action: Option<String>) -> Result<()> {
        let mut state = self.state_or_initial();
        let current = state.rendering.profile;
        let id = state.active_theme.clone();
        let action_str = action.as_deref().unwrap_or("toggle");
        let target = if matches!(action_str, "off" | "disable") {
            RenderingProfile::Static
        } else {
            let probe_resolved = if state.composition.atmosphere.is_none() {
                let pack = self.library.load_pack_readonly(&id)?;
                ResolvedTheme::from_pack(&pack, current)
            } else {
                let probe_loaded =
                    self.library
                        .load_readonly_for_profile(&self.platform, &id, current)?;
                self.resolve(&probe_loaded, &state, current)?
            };
            let declared = probe_resolved.declared_shader_profiles.clone();
            let available = probe_resolved.available_profiles();
            let preferred_dynamic = if probe_resolved.default_profile.is_dynamic() {
                Some(probe_resolved.default_profile)
            } else {
                declared.last().copied()
            };

            match action_str {
                "on" | "enable" => preferred_dynamic.ok_or_else(|| {
                    KisekiError::other(match self.ui.lang() {
                        Lang::Zh => {
                            format!("主题 `{id}` 未包含动态 Shader，仅支持 static / accessibility")
                        }
                        Lang::En => format!(
                            "theme '{id}' ships no live shader (supports static / accessibility)"
                        ),
                    })
                })?,
                "toggle" => {
                    if current.is_dynamic() {
                        RenderingProfile::Static
                    } else {
                        preferred_dynamic.ok_or_else(|| {
                            KisekiError::other(match self.ui.lang() {
                                Lang::Zh => format!(
                                    "主题 `{id}` 未包含动态 Shader，仅支持 static / accessibility"
                                ),
                                Lang::En => format!(
                                    "theme '{id}' ships no live shader (supports static / accessibility)"
                                ),
                            })
                        })?
                    }
                }
                other => {
                    let parsed: RenderingProfile = other.parse()?;
                    if !available.contains(&parsed) {
                        let owner = state
                            .composition
                            .atmosphere
                            .as_ref()
                            .map(ThemeId::as_str)
                            .unwrap_or(id.as_str());
                        return Err(self.unsupported_profile_error(owner, parsed, &available));
                    }
                    parsed
                }
            }
        };
        state.rendering.profile = target;
        let loaded = self.load_theme_for_profile(&id, target)?;
        let report = self.apply(&loaded, state, target, "live", None, false)?;
        let lang = self.ui.lang();
        let label = if target == RenderingProfile::Static {
            lang.pick(
                "动态 Shader：关闭（已切至 Static 纯静态）",
                "Live shader: off (switched to Static)",
            )
            .to_string()
        } else {
            match lang {
                Lang::Zh => format!(
                    "动态 Shader：开启（{}）",
                    ui::profile_label_for(target, lang)
                ),
                Lang::En => format!("Live shader: on ({})", ui::profile_label_for(target, lang)),
            }
        };
        self.after_simple(&report, &label)
    }

    fn bg(&mut self, value: String) -> Result<()> {
        let lang = self.ui.lang();
        let mut state = self.state_or_initial();
        let bg_label;
        state.rendering.bg_opacity_override = match value.trim() {
            "off" | "none" => {
                bg_label = lang
                    .pick("壁纸透明度：关闭 (0.00)", "Wallpaper opacity: off (0.00)")
                    .to_string();
                Some(0.0)
            }
            "reset" | "default" => {
                bg_label = lang
                    .pick(
                        "壁纸透明度：恢复主题默认",
                        "Wallpaper opacity: reset to theme default",
                    )
                    .to_string();
                None
            }
            raw => {
                let parsed: f64 = raw.parse().map_err(|_| {
                    let msg = match lang {
                        Lang::Zh => format!("无效的透明度 {raw:?}；请输入 0.0..1.0、off 或 reset"),
                        Lang::En => {
                            format!("invalid opacity {raw:?}; expected 0.0..1.0, off or reset")
                        }
                    };
                    KisekiError::other(msg)
                })?;
                if !(0.0..=1.0).contains(&parsed) {
                    let msg = match lang {
                        Lang::Zh => format!("透明度 {parsed} 超出 0.0..=1.0 范围"),
                        Lang::En => format!("opacity {parsed} is outside 0.0..=1.0"),
                    };
                    return Err(KisekiError::other(msg));
                }
                bg_label = match lang {
                    Lang::Zh => format!("壁纸透明度：{parsed:.2}"),
                    Lang::En => format!("Wallpaper opacity: {parsed:.2}"),
                };
                Some(parsed)
            }
        };
        let id = state.active_theme.clone();
        let profile = state.rendering.profile;
        let loaded = self.load_theme_for_profile(&id, profile)?;
        let report = self.apply(&loaded, state, profile, "bg", None, false)?;
        self.after_simple(&report, &bg_label)
    }

    fn font(&mut self, args: FontArgs) -> Result<()> {
        let lang = self.ui.lang();
        if args.lock && args.unlock {
            return Err(KisekiError::other(lang.pick(
                "--lock 与 --unlock 不能同时使用",
                "--lock and --unlock are mutually exclusive",
            )));
        }
        if args.style.is_none() && !args.lock && !args.unlock {
            return Err(KisekiError::other(lang.pick(
                "请指定字体名/字体库 ID、`reset`、`--lock` 或 `--unlock`",
                "specify a font family/catalog ID, `reset`, `--lock`, or `--unlock`",
            )));
        }
        if args.lock {
            self.config.font_locked = true;
            self.save_config()?;
        }
        if args.unlock {
            self.config.font_locked = false;
            self.save_config()?;
        }
        let mut state = self.state_or_initial();
        if args.lock {
            state.typography.locked = true;
        }
        if args.unlock {
            // Unlocking is a single concept stored in two places: the config
            // flag and the persisted state bit. Clear both or the next
            // `kiseki use` would still treat the font as locked.
            state.typography.locked = false;
        }
        let lang = self.ui.lang();
        let font_label = match args.style.as_deref() {
            Some("reset") => {
                state.typography.style_override = None;
                state.typography.size_override_pt = None;
                state.typography.locked = false;
                lang.pick("字体设置：恢复主题默认", "Font: reset to theme default")
                    .to_string()
            }
            Some(style) => {
                state.typography.style_override = Some(style.to_string());
                if let Some(size) = args.size {
                    if !(6.0..=36.0).contains(&size) {
                        return Err(KisekiError::other(lang.pick(
                            "字体大小必须在 6..36 pt 之间",
                            "font size must be within 6..36 points",
                        )));
                    }
                    state.typography.size_override_pt = Some(size);
                }
                if self.config.font_locked {
                    state.typography.locked = true;
                }
                match (state.typography.size_override_pt, lang) {
                    (Some(size), Lang::Zh) => format!("字体设置：{style} · {size:.1}pt"),
                    (Some(size), Lang::En) => format!("Font: {style} · {size:.1}pt"),
                    (None, Lang::Zh) => format!("字体设置：{style}"),
                    (None, Lang::En) => format!("Font: {style}"),
                }
            }
            None => {
                if args.lock {
                    lang.pick("字体锁定：已开启", "Font lock: enabled")
                        .to_string()
                } else {
                    lang.pick("字体锁定：已解除", "Font lock: disabled")
                        .to_string()
                }
            }
        };
        let id = state.active_theme.clone();
        let profile = state.rendering.profile;
        let loaded = self.load_theme_for_profile(&id, profile)?;
        let report = self.apply(&loaded, state, profile, "font", None, false)?;
        self.after_simple(&report, &font_label)
    }

    fn probe_installed_prompt_toolchains(&self) -> BTreeSet<PromptToolchain> {
        PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| {
                tc.probe_binaries()
                    .iter()
                    .any(|bin| self.platform.which(bin).is_some())
            })
            .collect()
    }

    fn parse_toolchain_tokens(raw_tokens: &[String]) -> Result<Vec<PromptToolchain>> {
        let mut out = Vec::new();
        for raw in raw_tokens {
            for part in raw.split(',') {
                let token = part.trim();
                if token.is_empty() {
                    continue;
                }
                for tc in PromptToolchain::expand_token(token)? {
                    if !out.contains(&tc) {
                        out.push(tc);
                    }
                }
            }
        }
        Ok(out)
    }

    fn active_prompt_preset_name(&self) -> String {
        let state = self.state_or_initial();
        let profile = state.rendering.profile;
        self.load_theme_for_profile(&state.active_theme, profile)
            .ok()
            .and_then(|loaded| self.resolve(&loaded, &state, profile).ok())
            .and_then(|resolved| {
                resolved
                    .overrides
                    .as_ref()
                    .and_then(|ov| ov.prompt.as_ref())
                    .and_then(|p| p.preset)
            })
            .unwrap_or(kiseki_schema::PromptPreset::TacticalBar)
            .as_str()
            .to_string()
    }

    fn apply_prompt_update(&mut self, command_label: &str) -> Result<TransactionReport> {
        if !self.dry_run {
            self.save_config()?;
        }
        let state = self.state_or_initial();
        let id = state.active_theme.clone();
        let profile = state.rendering.profile;
        let loaded = self.load_theme_for_profile(&id, profile)?;
        self.apply(
            &loaded,
            state,
            profile,
            command_label,
            Some("prompt,shell"),
            false,
        )
    }

    fn emit_prompt_mutation_result(
        &mut self,
        report: &TransactionReport,
        summary_zh: &str,
        summary_en: &str,
    ) -> Result<()> {
        let lang = self.ui.lang();
        if self.json {
            let enabled: Vec<&str> = self
                .config
                .prompt
                .resolve()
                .into_iter()
                .map(PromptToolchain::as_str)
                .collect();
            self.emit_json(json!({
                "promptPolicy": self.config.prompt_policy.as_str(),
                "promptToolchains": {
                    "preset": self.config.prompt.preset.as_str(),
                    "enabled": enabled,
                    "enable": self.config.prompt.enable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                    "disable": self.config.prompt.disable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                },
                "transaction": transaction_json(report),
            }));
        } else {
            let msg = lang.pick(summary_zh, summary_en);
            if self.dry_run {
                self.ui
                    .info(lang.pick("干跑模式：未写入任何文件", "Dry run: no files were written"));
                self.ui.info(msg);
            } else {
                self.ui.success(msg);
                if self.config.prompt_policy != PromptPolicy::ManagedTemplate {
                    self.ui.info(lang.pick(
                        "提示：当前 Prompt 策略并非主题完整模板；运行 `kiseki prompt policy managed-template` 即可立即生效",
                        "Tip: prompt policy is not `managed-template`; run `kiseki prompt policy managed-template` to activate",
                    ));
                }
                self.ui.print_reloads(report);
            }
        }
        check_apply_results(report, lang)
    }

    fn prompt(&mut self, args: PromptArgs) -> Result<()> {
        let lang = self.ui.lang();
        let sub = args.command.unwrap_or(PromptCommand::Status);
        match sub {
            PromptCommand::Status => {
                let preset_name = self.active_prompt_preset_name();
                let omp_path = self
                    .paths
                    .generated(kiseki_compiler::artifact_names::PROMPT_OMP);
                let starship_path = self
                    .paths
                    .generated(kiseki_compiler::artifact_names::STARSHIP_PALETTE);
                if self.json {
                    let enabled: Vec<&str> = self
                        .config
                        .prompt
                        .resolve()
                        .into_iter()
                        .map(PromptToolchain::as_str)
                        .collect();
                    self.emit_json(json!({
                        "promptPolicy": self.config.prompt_policy.as_str(),
                        "visualPreset": preset_name,
                        "promptToolchains": {
                            "preset": self.config.prompt.preset.as_str(),
                            "enabled": enabled,
                            "enable": self.config.prompt.enable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                            "disable": self.config.prompt.disable.iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                        },
                        "artifacts": {
                            "omp": omp_path,
                            "starship": starship_path,
                        },
                    }));
                } else {
                    self.ui.prompt_status(
                        self.config.prompt_policy,
                        &preset_name,
                        &self.config.prompt,
                        &omp_path,
                        &starship_path,
                    );
                }
                Ok(())
            }
            PromptCommand::List => {
                let installed = self.probe_installed_prompt_toolchains();
                if self.json {
                    let entries: Vec<serde_json::Value> = PromptToolchain::ALL
                        .iter()
                        .copied()
                        .map(|tc| {
                            json!({
                                "id": tc.as_str(),
                                "name": tc.display_name(),
                                "icon": tc.icon(),
                                "tier": tc.tier().as_str(),
                                "defaultEnabled": tc.default_enabled(),
                                "enabled": self.config.prompt.is_enabled(tc),
                                "installed": installed.contains(&tc),
                                "supportsStarship": tc.supports_starship(),
                                "description": tc.description(lang),
                            })
                        })
                        .collect();
                    self.emit_json(json!({
                        "promptPolicy": self.config.prompt_policy.as_str(),
                        "toolchains": entries,
                    }));
                } else {
                    self.ui.prompt_list(&self.config.prompt, &installed);
                }
                Ok(())
            }
            PromptCommand::Toolchains(tc_args) => {
                let installed = self.probe_installed_prompt_toolchains();
                let chosen_opt = if let Some(raw_set) = tc_args.set.as_deref() {
                    let trimmed = raw_set.trim();
                    match trimmed.to_ascii_lowercase().as_str() {
                        "" | "none" | "off" | "clear" => Some(Vec::new()),
                        "default" | "@default" => Some(
                            PromptToolchain::ALL
                                .iter()
                                .copied()
                                .filter(|tc| tc.default_enabled())
                                .collect(),
                        ),
                        "all" | "@all" => Some(PromptToolchain::ALL.to_vec()),
                        _ => Some(Self::parse_toolchain_tokens(&[trimmed.to_string()])?),
                    }
                } else if !self.json
                    && std::io::stdin().is_terminal()
                    && std::io::stdout().is_terminal()
                {
                    let state = self.state_or_initial();
                    let swatch = self
                        .load_theme_for_profile(&state.active_theme, state.rendering.profile)
                        .ok()
                        .and_then(|loaded| {
                            self.resolve(&loaded, &state, state.rendering.profile).ok()
                        })
                        .map(|t| ui::swatch_from_resolved(&t))
                        .unwrap_or_default();
                    let items: Vec<PromptToolchainItem> = PromptToolchain::ALL
                        .iter()
                        .copied()
                        .map(|tc| PromptToolchainItem {
                            toolchain: tc,
                            installed: installed.contains(&tc),
                            selected: self.config.prompt.is_enabled(tc),
                        })
                        .collect();
                    let title = lang.pick("选择 Prompt 工具链", "Select Prompt Toolchains");
                    match kiseki_tui::run_prompt_toolchains_picker(title, items, swatch, lang)? {
                        Some(selected) => Some(selected),
                        None => {
                            self.ui.info(lang.pick(
                                "已取消，未修改 Prompt 工具链",
                                "Cancelled; prompt toolchains unchanged",
                            ));
                            return Ok(());
                        }
                    }
                } else {
                    None
                };

                let Some(chosen) = chosen_opt else {
                    if self.json {
                        self.emit_json(json!({
                            "promptPolicy": self.config.prompt_policy.as_str(),
                            "enabled": self.config.prompt.resolve().iter().map(|tc| tc.as_str()).collect::<Vec<_>>(),
                        }));
                    } else {
                        self.ui.prompt_list(&self.config.prompt, &installed);
                    }
                    return Ok(());
                };

                self.config.prompt.set_from_selection(&chosen);
                let report = self.apply_prompt_update("prompt toolchains")?;
                let summary_zh = format!(
                    "Prompt 工具链已更新：{}",
                    self.config.prompt.summary(Lang::Zh)
                );
                let summary_en = format!(
                    "Prompt toolchains updated: {}",
                    self.config.prompt.summary(Lang::En)
                );
                self.emit_prompt_mutation_result(&report, &summary_zh, &summary_en)
            }
            PromptCommand::Enable { targets } => {
                let items = Self::parse_toolchain_tokens(&targets)?;
                if items.is_empty() {
                    return Err(KisekiError::other(lang.pick(
                        "请至少指定一个工具链 ID 或 @分组",
                        "specify at least one toolchain ID or @group",
                    )));
                }
                self.config.prompt.enable_all(&items);
                let names: Vec<&str> = items.iter().map(|tc| tc.as_str()).collect();
                let report = self.apply_prompt_update("prompt enable")?;
                let summary_zh = format!(
                    "已开启 Prompt 工具链：{}（{}）",
                    names.join(", "),
                    self.config.prompt.summary(Lang::Zh)
                );
                let summary_en = format!(
                    "Enabled prompt toolchains: {} ({})",
                    names.join(", "),
                    self.config.prompt.summary(Lang::En)
                );
                self.emit_prompt_mutation_result(&report, &summary_zh, &summary_en)
            }
            PromptCommand::Disable { targets } => {
                let items = Self::parse_toolchain_tokens(&targets)?;
                if items.is_empty() {
                    return Err(KisekiError::other(lang.pick(
                        "请至少指定一个工具链 ID 或 @分组",
                        "specify at least one toolchain ID or @group",
                    )));
                }
                self.config.prompt.disable_all(&items);
                let names: Vec<&str> = items.iter().map(|tc| tc.as_str()).collect();
                let report = self.apply_prompt_update("prompt disable")?;
                let summary_zh = format!(
                    "已关闭 Prompt 工具链：{}（{}）",
                    names.join(", "),
                    self.config.prompt.summary(Lang::Zh)
                );
                let summary_en = format!(
                    "Disabled prompt toolchains: {} ({})",
                    names.join(", "),
                    self.config.prompt.summary(Lang::En)
                );
                self.emit_prompt_mutation_result(&report, &summary_zh, &summary_en)
            }
            PromptCommand::Policy { policy } => {
                let parsed: PromptPolicy = policy.parse()?;
                self.config.prompt_policy = parsed;
                let report =
                    self.apply_prompt_update(&format!("prompt policy {}", parsed.as_str()))?;
                let summary_zh = format!(
                    "Prompt 策略已切换为：{}",
                    ui::prompt_policy_label_for(parsed, Lang::Zh)
                );
                let summary_en = format!(
                    "Prompt policy set to: {}",
                    ui::prompt_policy_label_for(parsed, Lang::En)
                );
                if self.json {
                    self.emit_json(json!({
                        "promptPolicy": parsed.as_str(),
                        "transaction": transaction_json(&report),
                    }));
                } else if self.dry_run {
                    self.ui.info(
                        lang.pick("干跑模式：未写入任何文件", "Dry run: no files were written"),
                    );
                    self.ui.info(lang.pick(&summary_zh, &summary_en));
                } else {
                    self.ui.success(lang.pick(&summary_zh, &summary_en));
                    self.ui.print_reloads(&report);
                }
                check_apply_results(&report, lang)
            }
            PromptCommand::Reset => {
                self.config.prompt.reset();
                let report = self.apply_prompt_update("prompt reset")?;
                let summary_zh = format!(
                    "Prompt 工具链已重置为默认：{}",
                    self.config.prompt.summary(Lang::Zh)
                );
                let summary_en = format!(
                    "Prompt toolchains reset to defaults: {}",
                    self.config.prompt.summary(Lang::En)
                );
                self.emit_prompt_mutation_result(&report, &summary_zh, &summary_en)
            }
        }
    }

    fn print_adapter_hints(&self, report: &TransactionReport) {
        for diagnostic in report.diagnostics.iter() {
            match diagnostic.code.as_str() {
                "adapter.wt.ambiguous-channel" => self.ui.warn(self.ui.lang().pick(
                    "无法识别当前 Windows Terminal 渠道。请将 KISEKI_WT_SETTINGS 设为目标 settings.json 的路径。",
                    "Windows Terminal channel could not be identified. Set KISEKI_WT_SETTINGS to the desired settings.json path.",
                )),
                "adapter.iterm2.select-profile" => self.ui.info(self.ui.lang().pick(
                    "已创建 iTerm2 动态配置 `Kiseki Active` — 请在 iTerm2 设置 -> Profiles 中选中（并建议设为默认）以立即生效。",
                    "Created iTerm2 Dynamic Profile `Kiseki Active` — select it in iTerm2 Settings -> Profiles (and set as Default) to see the theme.",
                )),
                "adapter.lazygit.include" => {
                    if let Some(hint) = &diagnostic.hint {
                        self.ui.info(hint);
                    }
                }
                _ => {}
            }
        }
    }

    fn after_simple(&mut self, report: &TransactionReport, summary: &str) -> Result<()> {
        if self.json {
            self.emit_json(transaction_json(report));
        } else if self.dry_run {
            let msg = match self.ui.lang() {
                Lang::Zh => format!(
                    "预览变更（未写入）：{summary} · {} · 将影响 {} 个目标",
                    report.state.active_theme,
                    report.targets.len()
                ),
                Lang::En => format!(
                    "Dry-run preview (not written): {summary} · {} · {} target(s)",
                    report.state.active_theme,
                    report.targets.len()
                ),
            };
            self.ui.info(&msg);
        } else {
            let summary = format!("{summary} · {}", report.state.active_theme);
            if report.has_blocking_targets() {
                self.ui.info(&summary);
                self.ui.partial_apply(report);
            } else {
                self.ui.success(&summary);
            }
            self.ui.print_reloads(report);
        }
        if !self.json {
            self.print_adapter_hints(report);
        }
        check_apply_results(report, self.ui.lang())
    }

    // ---------------------------------------------------------------- init
    fn init(&mut self, args: InitArgs) -> Result<()> {
        let detection = kiseki_pkg::detect_v1(&self.platform)?;
        let v1_detected = detection.is_some();
        // A v1 install carries preferences that must survive `init`, most
        // importantly a `static` (shader-less) profile chosen for performance.
        let v1_theme = detection
            .as_ref()
            .and_then(|detection| detection.preferences.theme.clone())
            .filter(|raw| self.theme_id(raw).is_ok());
        let v1_profile = detection.as_ref().map(|detection| {
            if detection.preferences.live {
                RenderingProfile::Balanced
            } else {
                RenderingProfile::Static
            }
        });

        let entries = self.library.list(&self.platform)?;
        let is_available = |id: &str| entries.iter().any(|entry| entry.id.as_str() == id);
        let fallback_theme = kiseki_pkg::default_theme_id().as_str().to_string();
        // A v1 theme (or a theme persisted by an earlier standalone migrate) can
        // be absent from the installed library; pin the fallback explicitly so an
        // unrelated community theme never hijacks the announced default.
        let lang = self.ui.lang();
        let v1_theme = v1_theme.map(|theme| {
            if is_available(&theme) {
                theme
            } else {
                self.ui.warn(&match lang {
                    Lang::Zh => {
                        format!("v1 主题 `{theme}` 在 v2 中不可用，已改用 {fallback_theme}")
                    }
                    Lang::En => {
                        format!("v1 theme '{theme}' is not available in v2; using {fallback_theme}")
                    }
                });
                fallback_theme.clone()
            }
        });
        let saved_theme = self.state.as_ref().map(|state| {
            let id = state.active_theme.as_str().to_string();
            if is_available(&id) {
                id
            } else {
                self.ui.warn(&match lang {
                    Lang::Zh => format!("已配置的主题 `{id}` 不可用，已改用 {fallback_theme}"),
                    Lang::En => {
                        format!("configured theme '{id}' is not available; using {fallback_theme}")
                    }
                });
                fallback_theme.clone()
            }
        });
        let items = self.build_picker_items(&entries);
        let user_prompt_config = self
            .registry
            .by_id("prompt")
            .map(|adapter| adapter.detect(self.env(), &self.platform))
            .transpose()?
            .is_some_and(|detection| !detection.notes.is_empty());
        let detected_shell = self.platform.env_var("SHELL").or_else(|| {
            if self.platform.os() == kiseki_types::OsKind::Windows {
                if self.platform.which("pwsh").is_some() {
                    Some("pwsh".to_string())
                } else if self.platform.which("powershell").is_some() {
                    Some("powershell".to_string())
                } else {
                    None
                }
            } else {
                None
            }
        });
        let lang = self.ui.lang();
        let input = InitWizardInput {
            themes: items,
            detected_terminal: self.env().current_terminal.clone(),
            detected_shell,
            v1_detected,
            user_prompt_config,
            default_render_only: self.render_only,
            default_theme: saved_theme.or(v1_theme).or(Some(fallback_theme)),
            default_profile: self
                .state
                .as_ref()
                .map(|state| state.rendering.profile)
                .or(v1_profile),
            lang,
        };
        let choices = if args.non_interactive {
            InitWizardChoices::non_interactive(&input)
        } else {
            match kiseki_tui::run_init_wizard(input)? {
                Some(choices) => choices,
                None => {
                    if self.json {
                        self.emit_json(json!({ "cancelled": true }));
                    } else {
                        self.ui.info(lang.pick(
                            "已取消初始化，未修改任何文件",
                            "Setup cancelled; no files were modified",
                        ));
                    }
                    return Ok(());
                }
            }
        };

        self.config.prompt_policy = choices.prompt_policy;
        self.config.render_only = choices.render_only || self.render_only;
        self.config.shell_aliases = args.aliases || choices.aliases;
        if let Some(pref) = self.explicit_lang {
            self.config.lang = pref;
        }
        // The transaction engine reads `render_only` from `self`/`env`, so the
        // freshly chosen policy has to reach both before anything runs.
        self.render_only = self.config.render_only;
        self.env.render_only = self.render_only;

        // Run v1 -> v2 migration only after user confirms (never on cancel).
        if let Some(detection) = detection {
            let plan = kiseki_pkg::plan_migration(&self.platform, detection)?;
            if self.dry_run {
                // `--dry-run` promises zero mutations, so the migration is
                // reported but never executed.
                if !self.json {
                    self.ui.migration_plan(&plan);
                    self.ui.info(lang.pick(
                        "预览变更（未写入）：跳过 v1 迁移",
                        "Dry-run preview (not written): skipping v1 migration",
                    ));
                }
            } else {
                if !args.non_interactive && !self.json {
                    self.ui.migration_plan(&plan);
                }
                let report = plan.execute_with_options(&self.platform, self.render_only)?;
                if !self.json {
                    self.ui.migration_report(&report);
                }
                self.state = State::load(&self.platform, &self.paths)?;
            }
        }

        self.save_config()?;

        let id = self.theme_id(&choices.theme)?;
        let profile = choices.profile;
        let loaded = self.load_theme_for_profile(&id, profile)?;
        let mut state = self.state_or_initial();
        state.active_theme = id;
        state.rendering.profile = profile;
        let (report, resolved) =
            self.apply_with_resolved(&loaded, state, profile, "init", None, true)?;
        let probes = self.probe_deps();
        let pwsh_profiles: Vec<PathBuf> = self
            .registry
            .by_id("pwsh")
            .and_then(|adapter| adapter.detect(self.env(), &self.platform).ok())
            .map(|det| {
                det.all_config_paths()
                    .into_iter()
                    .map(|(path, _)| path.to_path_buf())
                    .collect()
            })
            .unwrap_or_default();
        let env_ps1 = self
            .paths
            .generated(kiseki_compiler::artifact_names::ENV_PS1);
        let ps_assessment = powershell_policy::PowerShellPolicyAssessment::assess(
            &self.platform,
            &pwsh_profiles,
            &env_ps1,
        );
        if self.json {
            self.emit_json(json!({
                "choices": {
                    "theme": choices.theme,
                    "profile": choices.profile.as_str(),
                    "promptPolicy": choices.prompt_policy.as_str(),
                    "renderOnly": self.config.render_only,
                    "aliases": self.config.shell_aliases,
                },
                "transaction": transaction_json(&report),
                "deps": probes,
                "powershellPolicy": ps_assessment.to_json(),
            }));
        } else {
            let on_path = self.platform.which("kiseki").is_some();
            let current_exe = std::env::current_exe().ok();
            self.ui.init_summary(
                &self.config,
                &report.state,
                Some(&resolved),
                Some(&report),
                &self.paths,
                on_path,
                current_exe.as_deref(),
                &probes,
                ps_assessment.current_shell_is_blocked(),
            );
            self.print_adapter_hints(&report);
            let allow_prompt = !args.non_interactive
                && !self.dry_run
                && !self.ui.quiet()
                && std::io::stdin().is_terminal()
                && std::io::stdout().is_terminal();
            let stdin = std::io::stdin();
            let mut stdin_lock = stdin.lock();
            let mut stdout = std::io::stdout();
            powershell_policy::report_and_maybe_fix_after_init(
                &self.platform,
                &ps_assessment,
                &self.ui,
                self.config.render_only,
                allow_prompt,
                &mut stdin_lock,
                &mut stdout,
            );
        }
        check_apply_results(&report, self.ui.lang())
    }

    // -------------------------------------------------------------- doctor
    fn doctor(&mut self, args: DoctorArgs) -> Result<()> {
        let mut state = State::load(&self.platform, &self.paths)?;
        let config = Config::load(&self.platform, &self.paths);
        let config_for_report = match &config {
            Ok(config) => json!({
                "promptPolicy": config.prompt_policy.as_str(),
                "renderOnly": config.render_only,
            }),
            Err(error) => json!({ "error": error.to_string() }),
        };
        let lang = self.ui.lang();
        let mut report = doctor_for_lang(
            &self.platform,
            &self.registry,
            self.env(),
            state.as_ref(),
            config,
            lang,
        )?;
        if args.fix && self.dry_run {
            report.push(kiseki_tx::DoctorCheck::new(
                "doctor.fix",
                kiseki_tx::DoctorCheckStatus::Info,
                lang.pick(
                    "预览模式（--dry-run）：未删除锁文件，也未恢复预览会话",
                    "dry-run: no lock was removed and no preview was recovered",
                ),
            ));
        } else if args.fix {
            let mut fixed = Vec::new();
            if self.platform.exists(&self.paths.lock_file()) {
                let owner = self
                    .platform
                    .read_to_string(&self.paths.lock_file())?
                    .and_then(|raw| {
                        raw.trim()
                            .strip_prefix("pid=")
                            .and_then(|pid| pid.parse::<u32>().ok())
                    });
                if owner.is_none_or(|pid| !self.platform.process_alive(pid)) {
                    self.platform.remove_file(&self.paths.lock_file())?;
                    fixed.push(
                        lang.pick("已移除过期的锁文件", "removed stale lock file")
                            .to_string(),
                    );
                } else {
                    fixed.push(
                        lang.pick(
                            "锁文件正由存活进程持有，保持不变",
                            "lock is held by a live process; left in place",
                        )
                        .to_string(),
                    );
                }
            }
            if let Some(recovery) = PreviewSession::recover_stale(&self.platform, &self.paths)? {
                state = State::load(&self.platform, &self.paths)?;
                fixed.push(match lang {
                    Lang::Zh => format!("已从异常退出的预览会话恢复状态（pid {}）", recovery.pid),
                    Lang::En => {
                        format!("restored state from crashed preview (pid {})", recovery.pid)
                    }
                });
            }
            if self_update::cleanup_current_stale_old_binary() {
                fixed.push(match lang {
                    Lang::Zh => format!(
                        "已清理残留的旧版二进制备份 {}",
                        self_update::WINDOWS_OLD_BINARY_NAME
                    ),
                    Lang::En => format!(
                        "removed leftover {} backup",
                        self_update::WINDOWS_OLD_BINARY_NAME
                    ),
                });
            }
            if self.platform.os() == kiseki_types::OsKind::Windows {
                let mut ps1_candidates = vec![self
                    .paths
                    .generated(kiseki_compiler::artifact_names::ENV_PS1)];
                if let Some(Ok(det)) = self
                    .registry
                    .by_id("pwsh")
                    .map(|adapter| adapter.detect(self.env(), &self.platform))
                {
                    for (path, _) in det.all_config_paths() {
                        ps1_candidates.push(path.to_path_buf());
                    }
                }
                for ps1 in ps1_candidates {
                    if self.platform.exists(&ps1)
                        && self.platform.has_motw(&ps1)
                        && matches!(self.platform.clear_motw(&ps1), Ok(true))
                    {
                        fixed.push(match lang {
                            Lang::Zh => {
                                format!("已清除 {} 的网络标记（Zone.Identifier）", ps1.display())
                            }
                            Lang::En => format!(
                                "removed Mark of the Web (Zone.Identifier) from {}",
                                ps1.display()
                            ),
                        });
                    }
                }
            }
            for note in fixed {
                report.push(kiseki_tx::DoctorCheck::new(
                    "doctor.fix",
                    kiseki_tx::DoctorCheckStatus::Info,
                    note,
                ));
            }
        }

        let (active_loaded, theme_validation) = match state.as_ref() {
            Some(state) => match self.library.load_with_validation(
                &self.platform,
                &state.active_theme,
                kiseki_pkg::ValidationScope::AllProfiles,
                !self.dry_run,
            ) {
                Ok((loaded, validation)) => (Some(loaded), Some(validation)),
                Err(error) => {
                    // A broken active pack is a blocking finding, not something
                    // doctor may silently skip with `.ok()`.
                    report.push(kiseki_tx::DoctorCheck::new(
                        "theme.validate",
                        kiseki_tx::DoctorCheckStatus::Error,
                        match lang {
                            Lang::Zh => {
                                format!("当前主题 `{}` 无法加载：{error}", state.active_theme)
                            }
                            Lang::En => format!(
                                "active theme '{}' cannot be loaded: {error}",
                                state.active_theme
                            ),
                        },
                    ));
                    (None, None)
                }
            },
            None => (None, None),
        };

        if let Some(validation) = theme_validation.as_ref() {
            report.push(if validation.is_valid() {
                kiseki_tx::DoctorCheck::new(
                    "theme.validate",
                    kiseki_tx::DoctorCheckStatus::Ok,
                    match lang {
                        Lang::Zh => {
                            format!("当前主题包校验通过（{} 个文件）", validation.file_count)
                        }
                        Lang::En => format!(
                            "active theme pack is valid ({} files)",
                            validation.file_count
                        ),
                    },
                )
            } else {
                kiseki_tx::DoctorCheck::new(
                    "theme.validate",
                    kiseki_tx::DoctorCheckStatus::Error,
                    lang.pick(
                        "当前主题包存在阻断性校验错误",
                        "active theme pack has blocking validation errors",
                    ),
                )
            });
        }

        if let (Some(loaded), Some(state_ref)) = (active_loaded.as_ref(), state.as_ref()) {
            if let Ok(theme) = self.resolve(loaded, state_ref, state_ref.rendering.profile) {
                let (_, inventory) = self.font_inventory();
                let statuses =
                    font_status(&theme.typography.families, &inventory, self.platform.os());
                let missing: Vec<&str> = statuses
                    .iter()
                    .filter(|status| !status.installed)
                    .map(|status| status.requested.as_str())
                    .collect();
                if missing.is_empty() {
                    report.push(kiseki_tx::DoctorCheck::new(
                        "fonts.installed",
                        kiseki_tx::DoctorCheckStatus::Ok,
                        match lang {
                            Lang::Zh => format!("主题所需的 {} 套字族均已就绪", statuses.len()),
                            Lang::En => format!("{} theme font families resolved", statuses.len()),
                        },
                    ));
                } else {
                    report.push(
                        kiseki_tx::DoctorCheck::new(
                            "fonts.missing",
                            kiseki_tx::DoctorCheckStatus::Warning,
                            match lang {
                                Lang::Zh => format!("缺少主题推荐字体：{}", missing.join(", ")),
                                Lang::En => format!("missing theme fonts: {}", missing.join(", ")),
                            },
                        )
                        .with_hint(lang.pick(
                            "可运行 `kiseki fonts install` 下载安装；未安装前将自动回退到系统等宽/CJK 字体",
                            "the terminal falls back to an installed monospace/CJK font (run `kiseki fonts install` to install)",
                        )),
                    );
                }
            }
        }

        // Ask the real Ghostty binary when it is available; this is the only
        // check that can prove a generated config is accepted by the host.
        let ghostty_conf = self
            .paths
            .generated(kiseki_compiler::artifact_names::GHOSTTY_CONF);
        if self.platform.exists(&ghostty_conf) {
            match self.validate_ghostty_config_cached(&ghostty_conf) {
                Ok(Some(outcome)) if outcome.ok => report.push(kiseki_tx::DoctorCheck::new(
                    "adapter.ghostty.validate",
                    kiseki_tx::DoctorCheckStatus::Ok,
                    lang.pick(
                        "ghostty +validate-config 校验通过 generated/ghostty.conf",
                        "ghostty +validate-config accepted generated/ghostty.conf",
                    ),
                )),
                Ok(Some(outcome)) => report.push(kiseki_tx::DoctorCheck::new(
                    "adapter.ghostty.validate",
                    kiseki_tx::DoctorCheckStatus::Error,
                    match lang {
                        Lang::Zh => format!(
                            "ghostty 拒绝了 generated/ghostty.conf：{}",
                            outcome.stderr.trim()
                        ),
                        Lang::En => format!(
                            "ghostty rejected generated/ghostty.conf: {}",
                            outcome.stderr.trim()
                        ),
                    },
                )),
                Ok(None) => report.push(kiseki_tx::DoctorCheck::new(
                    "adapter.ghostty.validate",
                    kiseki_tx::DoctorCheckStatus::Info,
                    lang.pick(
                        "PATH 中未找到 ghostty，仅进行了静态检查",
                        "ghostty binary not on PATH; config was linted statically",
                    ),
                )),
                Err(error) => report.push(kiseki_tx::DoctorCheck::new(
                    "adapter.ghostty.validate",
                    kiseki_tx::DoctorCheckStatus::Warning,
                    match lang {
                        Lang::Zh => format!("无法运行 ghostty +validate-config：{error}"),
                        Lang::En => format!("could not run ghostty +validate-config: {error}"),
                    },
                )),
            }
        }

        let summary = self.probe_deps_summary();
        report.push(
            kiseki_tx::DoctorCheck::new(
                "deps.summary",
                if summary.missing + summary.incompatible == 0 {
                    kiseki_tx::DoctorCheckStatus::Ok
                } else {
                    kiseki_tx::DoctorCheckStatus::Warning
                },
                summary.format(lang),
            )
            .with_hint(lang.pick(
                "运行 `kiseki deps` 查看依赖状态与修复方式",
                "Run `kiseki deps` to inspect dependency status and remedies",
            )),
        );

        if self.config.auto_update_check {
            if let Some(notice) = self_update::cached_update_notice(
                &self.platform,
                &self.paths,
                self.config.update_channel,
            ) {
                report.push(
                    kiseki_tx::DoctorCheck::new(
                        "version.update",
                        kiseki_tx::DoctorCheckStatus::Info,
                        match lang {
                            Lang::Zh => format!(
                                "发现新版本 v{}（当前 v{} · 渠道 {}）",
                                notice.latest_version, notice.current_version, notice.channel
                            ),
                            Lang::En => format!(
                                "Update available: v{} (current v{} · channel {})",
                                notice.latest_version, notice.current_version, notice.channel
                            ),
                        },
                    )
                    .with_hint(lang.pick(
                        "运行 `kiseki update` 升级至最新版本",
                        "Run `kiseki update` to upgrade",
                    )),
                );
            }
        }

        if self.json {
            self.emit_json(json!({
                "checks": report.checks.iter().map(|check| json!({
                    "name": check.name,
                    "status": check.status.as_str(),
                    "message": check.message,
                    "hint": check.hint,
                })).collect::<Vec<_>>(),
                "state": state.as_ref().map(state_json),
                "config": config_for_report,
                "themeValidation": theme_validation.as_ref().map(|validation| json!({
                    "valid": validation.is_valid(),
                    "files": validation.file_count,
                    "bytes": validation.total_bytes,
                    "shaders": validation.shader_summaries(),
                    "diagnostics": validation.diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>(),
                })),
                "hasErrors": report.has_errors(),
            }));
            // Match human mode: a blocking finding is a non-zero exit, but the
            // JSON document is emitted exactly once above.
            if report.has_errors() {
                return Err(KisekiError::other(self.ui.lang().pick(
                    "doctor 发现阻断性问题，请查看上方诊断报告",
                    "doctor found blocking problems; see the report above",
                )));
            }
            return Ok(());
        }
        self.ui.doctor(&report);
        if let (Some(validation), Some(loaded)) =
            (theme_validation.as_ref(), active_loaded.as_ref())
        {
            self.ui.validation(&loaded.root, validation);
        }
        if report.has_errors() {
            return Err(KisekiError::other(
                "doctor found blocking problems; see the report above",
            ));
        }
        Ok(())
    }

    fn load_deps_cache(&self) -> (PathBuf, DepsCache) {
        let cache_path = self.paths.cache_dir().join("deps-cache.json");
        let cache = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<DepsCache>(&raw).ok())
            .filter(|loaded| loaded.version == DEPS_CACHE_VERSION)
            .unwrap_or_else(|| DepsCache {
                version: DEPS_CACHE_VERSION,
                ..DepsCache::default()
            });
        (cache_path, cache)
    }

    fn save_deps_cache(&self, cache_path: &Path, cache: &DepsCache) {
        if !self.dry_run {
            if let Ok(encoded) = serde_json::to_vec(cache) {
                let _ = kiseki_platform::fs::atomic_write_with_sync(
                    cache_path,
                    &encoded,
                    SyncMode::AtomicNoSync,
                );
            }
        }
    }

    fn validate_ghostty_config_cached(
        &self,
        ghostty_conf: &Path,
    ) -> Result<Option<kiseki_platform::ghostty::ValidationOutcome>> {
        let Some(binary) = kiseki_platform::ghostty::find_binary(&self.platform) else {
            return Ok(None);
        };
        let binary_key = binary.to_string_lossy().into_owned();
        let config_key = ghostty_conf.to_string_lossy().into_owned();
        let stamps = binary_stamp(&binary)
            .zip(binary_stamp(ghostty_conf))
            .zip(ghostty_referenced_file_stamps(ghostty_conf));
        if let Some((((b_len, b_s, b_n), (c_len, c_s, c_n)), refs)) = stamps.as_ref() {
            let (_, cache) = self.load_deps_cache();
            if let Some(cached) = cache.ghostty_validate.as_ref() {
                if cached.binary_path == binary_key
                    && cached.binary_len == *b_len
                    && cached.binary_mtime_secs == *b_s
                    && cached.binary_mtime_nanos == *b_n
                    && cached.config_path == config_key
                    && cached.config_len == *c_len
                    && cached.config_mtime_secs == *c_s
                    && cached.config_mtime_nanos == *c_n
                    && cached.referenced_files == *refs
                {
                    return Ok(Some(kiseki_platform::ghostty::ValidationOutcome {
                        ok: true,
                        stdout: String::new(),
                        stderr: String::new(),
                    }));
                }
            }
        }
        let outcome = kiseki_platform::validate_ghostty_config(&self.platform, ghostty_conf)?;
        if let (Some(out), Some((((b_len, b_s, b_n), (c_len, c_s, c_n)), refs))) =
            (outcome.as_ref(), stamps)
        {
            if out.ok && !self.dry_run {
                let (cache_path, mut cache) = self.load_deps_cache();
                cache.ghostty_validate = Some(CachedGhosttyValidation {
                    binary_path: binary_key,
                    binary_len: b_len,
                    binary_mtime_secs: b_s,
                    binary_mtime_nanos: b_n,
                    config_path: config_key,
                    config_len: c_len,
                    config_mtime_secs: c_s,
                    config_mtime_nanos: c_n,
                    referenced_files: refs,
                });
                self.save_deps_cache(&cache_path, &cache);
            }
        }
        Ok(outcome)
    }

    fn probe_deps(&self) -> Vec<deps::ToolProbe> {
        self.probe_deps_with_mode(false)
    }

    fn probe_deps_summary(&self) -> deps::Summary {
        deps::Summary::from_probes(&self.probe_deps_with_mode(true))
    }

    fn probe_deps_with_mode(&self, summary_only: bool) -> Vec<deps::ToolProbe> {
        let lang = self.ui.lang();
        let (cache_path, mut cache) = self.load_deps_cache();
        let mut dirty = false;
        let mut new_versions = Vec::new();
        let mut probes = deps::probe_all_cached_for_lang(
            &self.platform,
            summary_only,
            lang,
            |spec, path| {
                let (len, mtime_secs, mtime_nanos) = binary_stamp(path)?;
                let key = format!("{}:{}", spec.id, path.display());
                let entry = cache.versions.get(&key)?;
                (entry.len == len
                    && entry.mtime_secs == mtime_secs
                    && entry.mtime_nanos == mtime_nanos)
                    .then(|| entry.binary_version.clone())
            },
            |spec, path, version| {
                if let Some((len, mtime_secs, mtime_nanos)) = binary_stamp(path) {
                    let key = format!("{}:{}", spec.id, path.display());
                    new_versions.push((
                        key,
                        CachedBinaryVersion {
                            len,
                            mtime_secs,
                            mtime_nanos,
                            binary_version: version.map(str::to_string),
                        },
                    ));
                }
            },
        );
        if !new_versions.is_empty() {
            cache.versions.extend(new_versions);
            dirty = true;
        }
        if let Some(prompt) = probes.iter_mut().find(|tool| tool.tool_id == "oh-my-posh") {
            if let Some(binary) = prompt.path.as_deref() {
                prompt.compatible =
                    self.check_prompt_template_cached(binary, &mut cache, &mut dirty);
                if prompt.compatible == Some(false) && prompt.status == deps::ToolStatus::System {
                    prompt.remedy = match (self.platform.os(), lang) {
                        (kiseki_types::OsKind::MacOs, Lang::Zh) => {
                            "更新 PATH 中的 oh-my-posh（`brew upgrade oh-my-posh`）"
                        }
                        (kiseki_types::OsKind::MacOs, Lang::En) => {
                            "Update oh-my-posh on PATH (`brew upgrade oh-my-posh`)"
                        }
                        (kiseki_types::OsKind::Windows, Lang::Zh) => {
                            "更新 PATH 中的 oh-my-posh（`winget upgrade JanDeDobbeleer.OhMyPosh` 或运行 `kiseki deps install`）"
                        }
                        (kiseki_types::OsKind::Windows, Lang::En) => {
                            "Update oh-my-posh on PATH (`winget upgrade JanDeDobbeleer.OhMyPosh` or `kiseki deps install`)"
                        }
                        (kiseki_types::OsKind::Linux, Lang::Zh) => {
                            "更新 PATH 中的 oh-my-posh（或运行 `kiseki deps install`）"
                        }
                        (kiseki_types::OsKind::Linux, Lang::En) => {
                            "Update oh-my-posh on PATH (or run `kiseki deps install`)"
                        }
                    }
                    .to_owned();
                }
            }
        }
        if dirty {
            self.save_deps_cache(&cache_path, &cache);
        }
        probes
    }

    // Oh My Posh can migrate older config versions. Compare the segment types
    // to detect rejection even when export exits successfully with defaults.
    fn check_prompt_template_cached(
        &self,
        binary: &Path,
        cache: &mut DepsCache,
        dirty: &mut bool,
    ) -> Option<bool> {
        let spec = deps::TOOLS.iter().find(|tool| tool.id == "oh-my-posh")?;
        let deps::VersionRange::TemplateApi(api) = spec.version_range else {
            return None;
        };
        let path = self.paths.generated("prompt.omp.json");
        // Oh My Posh resolves `extends` as a local or remote config. Diagnostic
        // subprocesses only receive an absolute path to a self-contained file.
        if !path.is_absolute() {
            return None;
        }
        let raw = self.platform.read_to_string(&path).ok()??;
        let config: serde_json::Value = serde_json::from_str(&raw).ok()?;
        if config
            .as_object()?
            .keys()
            .any(|key| key.eq_ignore_ascii_case("extends"))
        {
            return None;
        }
        if config["version"].as_u64()? != api {
            return Some(false);
        }
        let segments = |config: &serde_json::Value| -> Option<Vec<Vec<String>>> {
            config["blocks"]
                .as_array()?
                .iter()
                .map(|block| {
                    block["segments"]
                        .as_array()?
                        .iter()
                        .map(|segment| segment["type"].as_str().map(str::to_owned))
                        .collect()
                })
                .collect()
        };
        let expected = segments(&config)?;
        let stamp = binary_stamp(binary);
        let key = binary.to_string_lossy().into_owned();
        if let Some((len, mtime_secs, mtime_nanos)) = stamp {
            if let Some(entry) = cache.prompt_compat.get(&key) {
                if entry.len == len
                    && entry.mtime_secs == mtime_secs
                    && entry.mtime_nanos == mtime_nanos
                    && entry.api == api
                    && entry.segments == expected
                {
                    return Some(entry.compatible);
                }
            }
        }
        let output = self
            .platform
            .run(
                binary.to_str()?,
                &["config", "export", "--config", path.to_str()?],
            )
            .ok()?;
        let exported = serde_json::from_str(&output.stdout).ok();
        let compatible =
            output.success() && exported.as_ref().and_then(segments).as_ref() == Some(&expected);
        if let Some((len, mtime_secs, mtime_nanos)) = stamp {
            cache.prompt_compat.insert(
                key,
                CachedPromptCompat {
                    len,
                    mtime_secs,
                    mtime_nanos,
                    api,
                    segments: expected,
                    compatible,
                },
            );
            *dirty = true;
        }
        Some(compatible)
    }

    // ------------------------------------------------------------ rollback
    fn rollback_tx(
        &self,
        manager: &TransactionManager<'_>,
        tx_id: &str,
    ) -> Result<kiseki_tx::RollbackReport> {
        let manifest = manager.read_journal(tx_id)?;
        let needs_artifacts = manifest
            .entries
            .iter()
            .any(|entry| entry.regenerable && entry.existed && entry.backup.is_none());
        let artifacts = if needs_artifacts {
            let before = &manifest.state_before;
            let profile = before.rendering.profile;
            match self
                .load_theme_for_profile(&before.active_theme, profile)
                .and_then(|loaded| {
                    let composition = self.composition(before);
                    let donors =
                        self.load_composition_donors(&composition, profile, Some(&loaded))?;
                    let resolved = self.resolve_with_donors(&loaded, before, profile, &donors)?;
                    self.compile_theme_with_donors(&loaded, &resolved, before, &donors, true)
                }) {
                Ok(output) => Some(output.artifacts),
                Err(error) => {
                    self.ui.warn(&match self.ui.lang() {
                        Lang::Zh => format!("回滚时无法重新编译生成产物（{error}）；仅恢复宿主配置备份"),
                        Lang::En => format!(
                            "could not recompile generated artefacts for rollback ({error}); restoring host backups only"
                        ),
                    });
                    None
                }
            }
        } else {
            None
        };
        manager.rollback_with_artifacts(tx_id, artifacts.as_ref())
    }

    fn rollback(&mut self, args: RollbackArgs) -> Result<()> {
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        if args.list {
            let summaries = manager.list_journals()?;
            if self.json {
                self.emit_json(json!({
                    "journals": summaries.iter().map(journal_json).collect::<Vec<_>>(),
                }));
            } else {
                self.ui.journals(&summaries);
            }
            return Ok(());
        }
        let tx_id = match args.tx_id {
            Some(tx_id) => tx_id,
            None => manager
                .list_journals()?
                .first()
                .map(|summary| summary.tx_id.clone())
                .ok_or_else(|| {
                    KisekiError::other(
                        self.ui
                            .lang()
                            .pick("没有可回滚的历史事务", "no transaction to roll back"),
                    )
                })?,
        };
        if self.dry_run {
            if self.json {
                self.emit_json(json!({ "dryRun": true, "txId": tx_id }));
            } else {
                let msg = match self.ui.lang() {
                    Lang::Zh => format!("预览变更（未写入）：将回滚事务 {tx_id}"),
                    Lang::En => format!(
                        "Dry-run preview (not written): would roll back transaction {tx_id}"
                    ),
                };
                self.ui.info(&msg);
            }
            return Ok(());
        }
        let report = self.rollback_tx(&manager, &tx_id)?;
        self.state = Some(report.state.clone());
        if self.json {
            self.emit_json(json!({
                "txId": report.tx_id,
                "restored": report.restored,
                "state": state_json(&report.state),
            }));
        } else {
            self.ui.rollback(&report);
        }
        Ok(())
    }

    // ------------------------------------------------------------- recover
    fn recover(&mut self, args: RecoverArgs) -> Result<()> {
        if !args.safe {
            return Err(KisekiError::other(self.ui.lang().pick(
                "仅支持 `kiseki recover --safe`；请附加 `--safe` 后重试",
                "only `kiseki recover --safe` is supported; add --safe to continue",
            )));
        }
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        if args.rollback && !self.dry_run {
            if let Some(summary) = manager.list_journals()?.first() {
                let report = self.rollback_tx(&manager, &summary.tx_id)?;
                self.state = Some(report.state.clone());
            }
        }
        let mut state = if args.rollback && self.dry_run {
            manager
                .latest_journal_state()?
                .or_else(|| State::load(&self.platform, &self.paths).ok().flatten())
        } else {
            match State::load(&self.platform, &self.paths) {
                Ok(state) => state,
                Err(error) => {
                    // A corrupt state.json is exactly what `recover` is for. Read
                    // the newest journal's `state_before` only: rolling back here
                    // would mutate host files (and must never happen on --dry-run).
                    self.ui.warn(&match self.ui.lang() {
                        Lang::Zh => format!("{error}；正在从最近一次事务日志重建状态"),
                        Lang::En => format!("{error}; rebuilding state from the last journal"),
                    });
                    manager.latest_journal_state()?
                }
            }
        }
        .unwrap_or_else(|| {
            State::new(kiseki_pkg::default_theme_id(), &self.platform.now_rfc3339())
        });

        // Apply the safe profile parameters in memory so both `--dry-run` and
        // real execution preview/apply the exact same theme and composition.
        state.rendering.profile = RenderingProfile::Static;
        state.rendering.bg_opacity_override = None;

        let mut loaded = match if self.dry_run {
            self.library.load_readonly_for_profile(
                &self.platform,
                &state.active_theme,
                RenderingProfile::Static,
            )
        } else {
            self.load_theme_for_profile(&state.active_theme, RenderingProfile::Static)
        } {
            Ok(loaded) => loaded,
            Err(error) => {
                let fallback = kiseki_pkg::default_theme_id();
                self.ui.warn(&match self.ui.lang() {
                    Lang::Zh => format!(
                        "当前主题 `{}` 无法加载（{error}），正在回退至 {fallback}",
                        state.active_theme
                    ),
                    Lang::En => format!(
                        "active theme '{}' cannot be loaded ({error}); falling back to {}",
                        state.active_theme, fallback
                    ),
                });
                state.composition.clear();
                state.active_theme = fallback.clone();
                if self.dry_run {
                    self.library.load_readonly_for_profile(
                        &self.platform,
                        &fallback,
                        RenderingProfile::Static,
                    )?
                } else {
                    self.library
                        .repair_bundled(&self.platform, fallback.as_str())?
                }
            }
        };

        // A composition donor may have been removed since the last `use`.
        // Dropping the stale layer is safer than leaving the shader mounted.
        if let Err(error) = self.resolve(&loaded, &state, RenderingProfile::Static) {
            if state.composition.is_empty() {
                return Err(error);
            }
            self.ui.warn(&match self.ui.lang() {
                Lang::Zh => format!("按层混搭无法解析（{error}），恢复前已自动清除"),
                Lang::En => {
                    format!("composition cannot be resolved ({error}); clearing it before recovery")
                }
            });
            state.composition.clear();
            if let Err(error) = self.resolve(&loaded, &state, RenderingProfile::Static) {
                let fallback = kiseki_pkg::default_theme_id();
                self.ui.warn(&match self.ui.lang() {
                    Lang::Zh => format!(
                        "当前主题 `{}` 无法解析（{error}），正在回退至 {fallback}",
                        state.active_theme
                    ),
                    Lang::En => format!(
                        "active theme '{}' cannot be resolved ({error}); falling back to {fallback}",
                        state.active_theme
                    ),
                });
                state.active_theme = fallback.clone();
                loaded = if self.dry_run {
                    self.library.load_readonly_for_profile(
                        &self.platform,
                        &fallback,
                        RenderingProfile::Static,
                    )?
                } else {
                    self.library
                        .repair_bundled(&self.platform, fallback.as_str())?
                };
            }
        }

        if self.dry_run {
            // Preview only: never abort a live preview session or touch disk.
            if self.json {
                self.emit_json(json!({
                    "dryRun": true,
                    "state": state_json(&state),
                }));
            } else {
                let msg = match self.ui.lang() {
                    Lang::Zh => format!(
                        "预览变更（未写入）：将恢复为 {} · static",
                        state.active_theme
                    ),
                    Lang::En => format!(
                        "Dry-run preview (not written): would recover {} · static",
                        state.active_theme
                    ),
                };
                self.ui.info(&msg);
            }
            return Ok(());
        }

        // Abort any active preview session *without* committing state yet; keep
        // `self.state` untouched so `apply_inner` records the pre-recovery state
        // as `state_before` in the journal.
        manager.prepare_safe_state(&mut state)?;
        state.rendering.profile = RenderingProfile::Static;

        let (report, _) = self.apply_inner(
            &loaded,
            state,
            RenderingProfile::Static,
            "recover --safe",
            None,
            false,
            true,
        )?;
        // Recovery is only successful when every target actually reached disk.
        // A read-only `generated/` file (or a read-only host config that still
        // points at the dynamic shader) means the live shader survived.
        let blocking: Vec<String> = report
            .targets
            .iter()
            .filter(|target| target.status.blocks_recovery(report.render_only))
            .map(|target| format!("{} ({})", target.target.display(), target.status.as_str()))
            .collect();
        if self.json {
            self.emit_json(json!({
                "ok": blocking.is_empty(),
                "state": state_json(&report.state),
                "transaction": transaction_json(&report),
                "blockingTargets": blocking,
            }));
        } else if blocking.is_empty() {
            self.ui.recover(&report.state);
        }
        if !blocking.is_empty() {
            return Err(KisekiError::other(format!(
                "recover --safe could not write every target: {}",
                blocking.join(", ")
            )));
        }
        Ok(())
    }

    // --------------------------------------------------------------- theme
    fn theme(&mut self, args: ThemeArgs) -> Result<()> {
        match args.command {
            ThemeCommand::List => {
                let entries = self.library.list(&self.platform)?;
                if self.json {
                    self.emit_json(json!({
                        "themes": entries.iter().map(theme_entry_json).collect::<Vec<_>>(),
                    }));
                } else {
                    let active = self
                        .state
                        .as_ref()
                        .map(|state| state.active_theme.as_str().to_string());
                    let active_agent = self.state.as_ref().and_then(|state| {
                        (state.agent.mode == AgentSlotMode::Independent).then(|| {
                            state
                                .agent
                                .effective_theme(&state.active_theme)
                                .as_str()
                                .to_string()
                        })
                    });
                    self.ui
                        .theme_list(&entries, active.as_deref(), active_agent.as_deref());
                }
            }
            ThemeCommand::Info { theme, no_preview } => {
                let state = self.state_or_initial();
                let id = match theme {
                    Some(raw) => self.theme_id(&raw)?,
                    None => state.active_theme.clone(),
                };
                let is_active = self
                    .state
                    .as_ref()
                    .is_some_and(|saved| saved.active_theme == id);
                let probe_profile = if is_active {
                    state.rendering.profile
                } else {
                    RenderingProfile::Balanced
                };
                let loaded =
                    self.library
                        .load_readonly_for_profile(&self.platform, &id, probe_profile)?;
                let resolved = if is_active {
                    self.resolve(&loaded, &state, state.rendering.profile)?
                } else {
                    let default_prof = loaded.pack.default_rendering_profile();
                    ResolvedTheme::from_pack(&loaded.pack, default_prof)
                };
                let mut contrast = resolved.contrast_report();
                if loaded.pack.manifest.category != ThemeCategory::Terminal
                    || loaded.pack.tokens.markdown.is_some()
                    || loaded.pack.tokens.agent.is_some()
                {
                    contrast
                        .checks
                        .extend(resolved.agent_contrast_report().checks);
                }
                if self.json {
                    let shader_decl = loaded
                        .pack
                        .tokens
                        .atmosphere
                        .as_ref()
                        .and_then(|atm| atm.shader.as_ref());
                    let wallpaper_decl = loaded
                        .pack
                        .tokens
                        .atmosphere
                        .as_ref()
                        .and_then(|atm| atm.wallpaper.as_ref());
                    let declared_profiles: Vec<&str> = resolved
                        .declared_shader_profiles
                        .iter()
                        .map(|p| p.as_str())
                        .collect();
                    let available_profiles: Vec<&str> = resolved
                        .available_profiles()
                        .into_iter()
                        .map(RenderingProfile::as_str)
                        .collect();
                    self.emit_json(json!({
                        "active": is_active,
                        "manifest": loaded.pack.manifest,
                        "source": loaded.source.as_str(),
                        "root": loaded.root,
                        "profiles": {
                            "declaredShaderProfiles": declared_profiles,
                            "availableProfiles": available_profiles,
                            "defaultProfile": resolved.default_profile.as_str(),
                            "requestedProfile": resolved.requested_profile.as_str(),
                            "effectiveProfile": resolved.profile.as_str(),
                        },
                        "shader": {
                            "enabled": resolved.shader_enabled,
                            "glsl": shader_decl.and_then(|s| s.glsl.as_deref()),
                            "hlsl": shader_decl.and_then(|s| s.hlsl.as_deref()),
                            "params": shader_decl.map(|s| &s.params),
                        },
                        "wallpaper": wallpaper_decl.map(|w| json!({
                            "path": w.path,
                            "opacity": w.opacity,
                            "alignment": w.alignment.map(|a| a.as_str()),
                            "fit": w.fit.map(|f| f.as_str()),
                        })),
                        "typography": {
                            "families": resolved.typography.families,
                            "sizePt": resolved.typography.size_pt,
                            "ligatures": resolved.typography.ligatures,
                        },
                        "contrast": contrast.checks.iter().map(|check| json!({
                            "name": check.name,
                            "ratio": check.ratio,
                            "minimum": check.minimum,
                            "passes": check.passes_minimum(),
                        })).collect::<Vec<_>>(),
                    }));
                } else {
                    self.ui.theme_info(
                        &loaded.pack,
                        loaded.source,
                        &resolved,
                        &contrast,
                        &loaded.root,
                        is_active,
                    );
                    if !no_preview
                        && !self.ui.quiet()
                        && std::io::stdout().is_terminal()
                        && !kiseki_tui::preview_img::is_preview_disabled_by_env()
                    {
                        if let Some(bytes) = self.library.preview_image_bytes(&id) {
                            let cache_dir =
                                (!self.dry_run).then(|| self.paths.cache_dir().join("previews"));
                            println!();
                            if let Some(proto) = kiseki_tui::render_inline_preview_stdout_cached(
                                &bytes,
                                72,
                                16,
                                cache_dir.as_deref(),
                            ) {
                                self.ui.preview_caption(proto);
                            }
                        }
                    }
                }
            }
            ThemeCommand::Init {
                id,
                dir,
                name,
                author,
                appearance,
                category,
                tuned_for,
                with_shader,
                force,
            } => {
                let theme_id = self.new_pack_theme_id(&id)?;
                let parsed_appearance: Appearance = appearance.parse()?;
                let parsed_category: ThemeCategory = category.parse()?;
                let parsed_tuned_for: Vec<String> = tuned_for
                    .as_deref()
                    .map(|raw| {
                        raw.split(',')
                            .map(|part| part.trim().to_ascii_lowercase())
                            .filter(|part| !part.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let display_name =
                    name.unwrap_or_else(|| kiseki_pkg::title_case_id(theme_id.as_str()));
                let target_dir = dir.unwrap_or_else(|| PathBuf::from(theme_id.as_str()));
                if self.dry_run {
                    if self.json {
                        self.emit_json(json!({
                            "dryRun": true,
                            "id": theme_id.as_str(),
                            "name": display_name,
                            "appearance": parsed_appearance.as_str(),
                            "category": parsed_category.as_str(),
                            "tunedFor": parsed_tuned_for,
                            "withShader": with_shader,
                            "root": target_dir,
                        }));
                    } else {
                        let msg = match self.ui.lang() {
                            Lang::Zh => format!(
                                "预览变更（未写入）：将在 {} 创建主题脚手架 {}",
                                target_dir.display(),
                                theme_id
                            ),
                            Lang::En => format!(
                                "Dry-run preview (not written): would scaffold theme {} at {}",
                                theme_id,
                                target_dir.display()
                            ),
                        };
                        self.ui.info(&msg);
                    }
                    return Ok(());
                }
                let result = kiseki_pkg::scaffold_theme_pack(
                    &target_dir,
                    &kiseki_pkg::ScaffoldOptions {
                        id: theme_id,
                        name: display_name,
                        author,
                        appearance: parsed_appearance,
                        category: parsed_category,
                        tuned_for: parsed_tuned_for,
                        with_shader,
                        force,
                    },
                )?;
                if self.json {
                    self.emit_json(json!({
                        "id": result.id,
                        "root": result.root,
                        "files": result.files,
                    }));
                } else {
                    let created_msg = match self.ui.lang() {
                        Lang::Zh => format!(
                            "已创建主题脚手架 `{}`（{} 个文件）：{}",
                            result.id,
                            result.files.len(),
                            result.root.display()
                        ),
                        Lang::En => format!(
                            "Created starter theme `{}` ({} files) at {}",
                            result.id,
                            result.files.len(),
                            result.root.display()
                        ),
                    };
                    self.ui.success(&created_msg);
                    let next_msg = match self.ui.lang() {
                        Lang::Zh => format!(
                            "下一步：运行 `kiseki theme validate {}` 与 `kiseki theme install {}`",
                            result.root.display(),
                            result.root.display()
                        ),
                        Lang::En => format!(
                            "Next: run `kiseki theme validate {}` and `kiseki theme install {}`",
                            result.root.display(),
                            result.root.display()
                        ),
                    };
                    self.ui.info(&next_msg);
                }
            }
            ThemeCommand::Import {
                from,
                path,
                id,
                dir,
                name,
                author,
                category,
                force,
            } => {
                let format: kiseki_pkg::ImportFormat = from.parse()?;
                let parsed_category: ThemeCategory = category.parse()?;
                let parsed_id = match id.as_deref() {
                    Some(raw) => Some(self.new_pack_theme_id(raw)?),
                    None => None,
                };
                let target_dir = dir.unwrap_or_else(|| {
                    let default_id = parsed_id
                        .as_ref()
                        .map(|t| t.as_str().to_string())
                        .or_else(|| {
                            path.file_stem()
                                .and_then(|s| s.to_str())
                                .map(kiseki_pkg::import::sanitize_id_string)
                        })
                        .unwrap_or_else(|| "imported-theme".to_string());
                    PathBuf::from(default_id)
                });
                if self.dry_run {
                    if self.json {
                        self.emit_json(json!({
                            "dryRun": true,
                            "from": format.as_str(),
                            "source": path,
                            "root": target_dir,
                            "category": parsed_category.as_str(),
                        }));
                    } else {
                        let msg = match self.ui.lang() {
                            Lang::Zh => format!(
                                "预览变更（未写入）：将从 {} ({}) 导入至 {}",
                                path.display(),
                                format.as_str(),
                                target_dir.display()
                            ),
                            Lang::En => format!(
                                "Dry-run preview (not written): would import {} ({}) into {}",
                                path.display(),
                                format.as_str(),
                                target_dir.display()
                            ),
                        };
                        self.ui.info(&msg);
                    }
                    return Ok(());
                }
                let result = kiseki_pkg::import_theme_pack(
                    &target_dir,
                    &kiseki_pkg::ImportOptions {
                        format,
                        source: path,
                        id: parsed_id,
                        name,
                        author,
                        category: parsed_category,
                        force,
                    },
                )?;
                let validation = kiseki_pkg::validate_theme_dir(&result.root)?;
                if self.json {
                    self.emit_json(json!({
                        "id": result.id,
                        "name": result.name,
                        "appearance": result.appearance.as_str(),
                        "surfaceMode": result.surface_mode.as_str(),
                        "tunedFor": result.tuned_for,
                        "root": result.root,
                        "files": result.files,
                        "warnings": result.warnings,
                        "valid": validation.is_valid(),
                    }));
                } else {
                    let lang = self.ui.lang();
                    let msg = match lang {
                        Lang::Zh => format!(
                            "已从 {} 升维导入主题 `{}`（{} · {} · surface={}）：{}",
                            format.as_str(),
                            result.id,
                            result.name,
                            result.appearance.as_str(),
                            result.surface_mode.as_str(),
                            result.root.display()
                        ),
                        Lang::En => format!(
                            "Imported `{}` ({} · {} · surface={}) from {} into {}",
                            result.id,
                            result.name,
                            result.appearance.as_str(),
                            result.surface_mode.as_str(),
                            format.as_str(),
                            result.root.display()
                        ),
                    };
                    self.ui.success(&msg);
                    for warning in &result.warnings {
                        self.ui.warn(warning);
                    }
                    let next = match lang {
                        Lang::Zh => format!(
                            "下一步：运行 `kiseki theme install {}` 与 `kiseki use {}`",
                            result.root.display(),
                            result.id
                        ),
                        Lang::En => format!(
                            "Next: run `kiseki theme install {}` and `kiseki use {}`",
                            result.root.display(),
                            result.id
                        ),
                    };
                    self.ui.info(&next);
                }
            }
            ThemeCommand::Validate { path } => {
                let validation = kiseki_pkg::validate_theme_dir(&path)?;
                if self.json {
                    self.emit_json(json!({
                        "path": path,
                        "valid": validation.is_valid(),
                        "files": validation.file_count,
                        "bytes": validation.total_bytes,
                        "diagnostics": validation.diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>(),
                        "shaders": validation.shader_summaries(),
                        "contrast": validation.contrast.as_ref().map(|contrast| contrast.checks.iter().map(|check| json!({
                            "name": check.name,
                            "ratio": check.ratio,
                            "minimum": check.minimum,
                            "passes": check.passes_minimum(),
                        })).collect::<Vec<_>>()),
                    }));
                } else {
                    self.ui.validation(&path, &validation);
                }
                if !validation.is_valid() {
                    return Err(KisekiError::schema(self.ui.lang().pick(
                        "主题包存在阻断性校验错误",
                        "theme pack has blocking errors",
                    )));
                }
            }
            ThemeCommand::Install {
                target,
                force,
                local,
                gallery,
                no_fonts,
            } => {
                let client = self.gallery_client();
                let report = client.install_target(
                    &self.platform,
                    &target,
                    force,
                    local,
                    gallery,
                    self.dry_run,
                )?;
                if self.dry_run {
                    if self.json {
                        self.emit_json(json!({
                            "dryRun": true,
                            "id": report.id,
                            "source": report.source_kind,
                            "path": report.path,
                            "valid": report.valid,
                            "files": report.file_count,
                            "bytes": report.total_bytes,
                        }));
                    } else {
                        let msg = match self.ui.lang() {
                            Lang::Zh => format!(
                                "预览变更（未写入）：将从 {} 安装 {}（{} 个文件）",
                                report.source_kind, report.id, report.file_count
                            ),
                            Lang::En => format!(
                                "Dry-run preview (not written): would install {} from {} ({} files)",
                                report.id, report.source_kind, report.file_count
                            ),
                        };
                        self.ui.info(&msg);
                    }
                    if !report.valid {
                        return Err(KisekiError::schema("theme pack has blocking errors"));
                    }
                    return Ok(());
                }
                if !self.json {
                    let dest = report
                        .path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    let msg = match self.ui.lang() {
                        Lang::Zh => format!(
                            "已从 {} 安装 `{}`（{} 个文件，{:.1} KiB）→ {}",
                            report.source_kind,
                            report.id,
                            report.file_count,
                            report.total_bytes as f64 / 1024.0,
                            dest
                        ),
                        Lang::En => format!(
                            "Installed {} from {} ({} files, {:.1} KiB) at {}",
                            report.id,
                            report.source_kind,
                            report.file_count,
                            report.total_bytes as f64 / 1024.0,
                            dest
                        ),
                    };
                    self.ui.success(&msg);
                }
                let auto_fonts = self.maybe_auto_install_fonts_for_theme(&report.id, no_fonts);
                if self.json {
                    self.emit_json(json!({
                        "id": report.id,
                        "source": report.source_kind,
                        "path": report.path,
                        "files": report.file_count,
                        "bytes": report.total_bytes,
                        "origin": report.origin,
                        "autoFonts": auto_fonts,
                    }));
                }
            }
            ThemeCommand::Update { theme, all } => {
                let target = if all { None } else { theme.as_deref() };
                let client = self.gallery_client();
                let outcomes = client.update_installed(&self.platform, target, self.dry_run)?;
                if self.json {
                    self.emit_json(json!({
                        "dryRun": self.dry_run,
                        "updates": outcomes,
                    }));
                } else {
                    self.ui.theme_updates(&outcomes, self.dry_run);
                }
            }
            ThemeCommand::Remove { theme } => {
                let id = self.theme_id(&theme)?;
                if self.dry_run {
                    // Resolve the id exactly like the real removal would, but
                    // stop before deleting anything.
                    let path = self.paths.community_themes_dir().join(id.store_rel_path());
                    if self.json {
                        self.emit_json(
                            json!({ "dryRun": true, "removed": id.as_str(), "path": path }),
                        );
                    } else {
                        let msg = match self.ui.lang() {
                            Lang::Zh => {
                                format!("预览变更（未写入）：将从 {} 移除 {}", path.display(), id)
                            }
                            Lang::En => format!(
                                "Dry-run preview (not written): would remove {} from {}",
                                id,
                                path.display()
                            ),
                        };
                        self.ui.info(&msg);
                    }
                    return Ok(());
                }
                let removed = kiseki_pkg::remove_installed(&self.platform, id.as_str())?;
                let _ = OriginRegistry::remove(&self.platform, &self.paths, id.as_str());
                if id.as_str() != theme {
                    let _ = OriginRegistry::remove(&self.platform, &self.paths, &theme);
                }
                if self.json {
                    self.emit_json(json!({ "removed": id.as_str(), "path": removed }));
                } else {
                    let msg = match self.ui.lang() {
                        Lang::Zh => format!("已移除社区主题 `{id}`"),
                        Lang::En => format!("Removed community theme `{id}`"),
                    };
                    self.ui.success(&msg);
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------- gallery
    fn gallery(&mut self, args: GalleryArgs) -> Result<()> {
        let client = self.gallery_client();
        match args.command {
            GalleryCommand::Sources => {
                let sources = client.sources().to_vec();
                if self.json {
                    self.emit_json(json!({
                        "sources": sources,
                        "githubProxy": self.config.gallery.github_proxy,
                        "cacheTtlSecs": self.config.gallery.cache_ttl_secs,
                    }));
                } else {
                    let lang = self.ui.lang();
                    self.ui
                        .header(lang.pick("Kiseki Gallery 索引源", "Kiseki Gallery Index Sources"));
                    for (idx, src) in sources.iter().enumerate() {
                        self.ui.bullet(&format!("[{}] {src}", idx + 1));
                    }
                    if let Some(proxy) = self.config.gallery.github_proxy.as_deref() {
                        self.ui
                            .kv(lang.pick("GitHub 代理前缀", "GitHub Proxy"), proxy);
                    }
                }
            }
            GalleryCommand::Refresh => {
                let loaded = client.load_index(true)?;
                for warning in &loaded.warnings {
                    if !self.json {
                        self.ui.warn(warning);
                    }
                }
                if self.json {
                    self.emit_json(json!({
                        "source": loaded.source,
                        "themes": loaded.index.themes.len(),
                        "generatedAt": loaded.index.generated_at,
                        "fromCache": loaded.from_cache,
                        "stale": loaded.stale,
                        "warnings": loaded.warnings,
                    }));
                } else {
                    let msg = match self.ui.lang() {
                        Lang::Zh => format!(
                            "已刷新社区主题索引：共 {} 套主题（来源 {}）",
                            loaded.index.themes.len(),
                            loaded.source
                        ),
                        Lang::En => format!(
                            "Refreshed Gallery index: {} theme(s) from {}",
                            loaded.index.themes.len(),
                            loaded.source
                        ),
                    };
                    self.ui.success(&msg);
                }
            }
            GalleryCommand::Search {
                query,
                sort,
                dark,
                light,
                category,
                tuned_for,
                shader,
                wallpaper,
                tag,
                refresh,
            } => {
                if dark && light {
                    return Err(KisekiError::other(
                        "--dark and --light are mutually exclusive",
                    ));
                }
                let sort: GallerySort = sort.parse()?;
                let parsed_category = match category.as_deref() {
                    Some(raw) => Some(raw.parse::<ThemeCategory>()?),
                    None => None,
                };
                let appearance = if dark {
                    Some(Appearance::Dark)
                } else if light {
                    Some(Appearance::Light)
                } else {
                    None
                };
                let loaded = client.load_index(refresh)?;
                for warning in &loaded.warnings {
                    if !self.json {
                        self.ui.warn(warning);
                    }
                }
                let filter = GalleryFilter {
                    query,
                    appearance,
                    category: parsed_category,
                    tuned_for,
                    has_shader: shader,
                    has_wallpaper: wallpaper,
                    tag,
                    sort,
                };
                let matches = filter_and_sort(&loaded.index.themes, &filter);
                let installed: BTreeSet<String> = self
                    .library
                    .list(&self.platform)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.id.into_string())
                    .collect();

                if self.json {
                    self.emit_json(json!({
                        "source": loaded.source,
                        "fromCache": loaded.from_cache,
                        "stale": loaded.stale,
                        "sort": sort.as_str(),
                        "count": matches.len(),
                        "themes": matches.iter().map(|theme| {
                            let canonical_id = theme.canonical_id();
                            let is_installed = installed.contains(&canonical_id)
                                || (theme.owner_slug().is_none() && installed.contains(&theme.id));
                            json!({
                                "id": theme.id,
                                "owner": theme.owner_slug(),
                                "qualifiedId": canonical_id,
                                "name": theme.name,
                                "nameI18n": theme.name_i18n,
                                "displayName": theme.name_for(self.ui.lang()),
                                "subtitle": theme.subtitle_for(self.ui.lang()),
                                "description": theme.description,
                                "version": theme.version,
                                "appearance": theme.appearance.as_str(),
                                "category": theme.category.as_str(),
                                "tunedFor": theme.tuned_for,
                                "tags": theme.tags,
                                "authors": theme.authors,
                                "license": theme.license,
                                "repo": theme.repo,
                                "commit": theme.commit,
                                "updatedAt": theme.updated_at,
                                "installed": is_installed,
                                "capabilities": theme.capabilities,
                                "metrics": theme.metrics,
                                "preview": theme.preview,
                            })
                        }).collect::<Vec<_>>(),
                    }));
                } else {
                    self.ui.gallery_list(
                        &matches,
                        sort,
                        &installed,
                        loaded.from_cache,
                        loaded.stale,
                    );
                }
            }
            GalleryCommand::Info {
                id,
                refresh,
                no_preview,
            } => {
                let loaded = client.load_index(refresh)?;
                let theme = loaded.index.resolve_unique(&id)?;
                let canonical_id = theme.canonical_id();
                let updates = client.load_updates().ok().flatten().and_then(|u| {
                    u.themes
                        .get(&canonical_id)
                        .or_else(|| u.themes.get(&theme.id))
                        .cloned()
                });
                let installed = self
                    .library
                    .list(&self.platform)
                    .unwrap_or_default()
                    .iter()
                    .any(|e| {
                        e.id.as_str() == canonical_id
                            || (theme.owner_slug().is_none() && e.id.as_str() == theme.id)
                    });
                if self.json {
                    self.emit_json(json!({
                        "theme": theme,
                        "qualifiedId": canonical_id,
                        "installed": installed,
                        "updates": updates,
                    }));
                } else {
                    self.ui.gallery_info(theme, updates.as_ref(), installed);
                    if !no_preview
                        && !self.ui.quiet()
                        && std::io::stdout().is_terminal()
                        && !kiseki_tui::preview_img::is_preview_disabled_by_env()
                    {
                        if let Some(thumb_url) =
                            theme.preview.thumb_url.as_deref().filter(|u| !u.is_empty())
                        {
                            if let Ok(bytes) =
                                client.fetch_thumbnail_bytes(&canonical_id, thumb_url)
                            {
                                let cache_dir = (!self.dry_run)
                                    .then(|| self.paths.cache_dir().join("previews"));
                                println!();
                                if let Some(proto) = kiseki_tui::render_inline_preview_stdout_cached(
                                    &bytes,
                                    72,
                                    16,
                                    cache_dir.as_deref(),
                                ) {
                                    self.ui.preview_caption(proto);
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // --------------------------------------------------------------- fonts
    fn maybe_auto_install_fonts_for_theme(
        &mut self,
        theme_id: &str,
        no_fonts: bool,
    ) -> Option<deps_install::AutoThemeFontsReport> {
        if no_fonts || self.dry_run {
            return None;
        }
        if self.platform.env_var("KISEKI_AUTO_FONTS").is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off"
            )
        }) {
            return None;
        }
        let Ok(id) = self.theme_id(theme_id) else {
            return None;
        };
        let state = self.state_or_initial();
        let Ok(loaded) = self.load_theme_for_profile(&id, state.rendering.profile) else {
            return None;
        };
        let typography = loaded.pack.tokens.typography.as_ref()?;
        let families = &typography.families;
        if families.is_empty() {
            return None;
        }
        let (_, inventory) = self.font_inventory();
        let opts = deps_install::DepsInstallOptions {
            version: self
                .platform
                .env_var("KISEKI_VERSION")
                .filter(|s| !s.is_empty()),
            repo: self
                .platform
                .env_var("KISEKI_REPO")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| deps_install::DEFAULT_REPO.to_string()),
            dl_base: self
                .platform
                .env_var("KISEKI_DL_BASE")
                .filter(|s| !s.is_empty()),
            mirror: self
                .platform
                .env_var("KISEKI_MIRROR")
                .filter(|s| !s.is_empty()),
            concurrency: deps_install::DEFAULT_CONCURRENCY,
            json: self.json,
            quiet: self.ui.quiet(),
            lang: self.ui.lang(),
            ..Default::default()
        };
        let report = deps_install::auto_install_theme_fonts(
            &self.platform,
            &self.paths,
            families,
            &inventory,
            &opts,
        );
        if !self.json && !self.ui.quiet() {
            let lang = self.ui.lang();
            if !report.installed.is_empty() {
                let list = report.installed.join(", ");
                let msg = match lang {
                    Lang::Zh => format!("已自动补齐主题所需字体：{list}"),
                    Lang::En => format!("Automatically installed theme fonts: {list}"),
                };
                self.ui.success(&msg);
            }
            if !report.failed.is_empty() {
                let list = report.failed.join(", ");
                let msg = match lang {
                    Lang::Zh => format!(
                        "未能自动下载字体（{list}），可稍后运行 `kiseki fonts install theme` 重试"
                    ),
                    Lang::En => format!(
                        "Could not auto-install fonts ({list}); run `kiseki fonts install theme` later to retry"
                    ),
                };
                self.ui.warn(&msg);
            }
        }
        Some(report)
    }

    fn fonts(&mut self, args: FontsArgs) -> Result<()> {
        match args.command {
            FontsCommand::Status => {
                let state = self.state_or_initial();
                let loaded =
                    self.load_theme_for_profile(&state.active_theme, state.rendering.profile)?;
                let theme = self.resolve(&loaded, &state, state.rendering.profile)?;
                let (dirs, inventory) = self.font_inventory();
                let cat = deps_install::load_cached_font_catalog(&self.paths);
                let statuses = kiseki_platform::font_status_with_catalog(
                    &theme.typography.families,
                    &inventory,
                    self.platform.os(),
                    &cat,
                );
                if self.json {
                    self.emit_json(json!({
                        "families": statuses.iter().map(|status| json!({
                            "requested": status.requested,
                            "catalogId": status.catalog_id,
                            "resolvedFamily": status.resolved_family,
                            "installed": status.installed,
                            "path": status.path,
                        })).collect::<Vec<_>>(),
                        "scannedDirs": dirs,
                    }));
                } else {
                    self.ui.fonts(&statuses, &theme.typography.families);
                }
            }
            FontsCommand::List { refresh } => {
                let timeouts = release_net::IoTimeouts::from_env(&self.platform);
                let dl_base = self
                    .platform
                    .env_var("KISEKI_DL_BASE")
                    .filter(|s| !s.is_empty());
                let mirror = self
                    .platform
                    .env_var("KISEKI_MIRROR")
                    .filter(|s| !s.is_empty());
                let mirrors = release_net::build_mirror_origins(
                    dl_base.as_deref(),
                    mirror.as_deref(),
                    &self.platform,
                );
                let loopback_only = release_net::is_loopback_only(dl_base.as_deref());
                let cat = if refresh {
                    deps_install::load_effective_font_catalog(
                        &self.platform,
                        &self.paths,
                        &mirrors,
                        loopback_only,
                        timeouts,
                        true,
                        self.dry_run,
                    )
                } else {
                    deps_install::load_cached_font_catalog(&self.paths)
                };
                let (_, inventory) = self.font_inventory();
                let os = self.platform.os();
                let rows: Vec<_> = cat
                    .fonts
                    .iter()
                    .map(|entry| {
                        let st = kiseki_platform::font_status_with_catalog(
                            std::slice::from_ref(&entry.id),
                            &inventory,
                            os,
                            &cat,
                        );
                        let installed = st.first().is_some_and(|s| s.installed);
                        (entry, installed)
                    })
                    .collect();
                if self.json {
                    self.emit_json(json!({
                        "version": cat.version,
                        "fonts": rows.iter().map(|(e, installed)| json!({
                            "id": e.id,
                            "displayName": e.display_name,
                            "license": e.license,
                            "version": e.version,
                            "core": e.core,
                            "installed": installed,
                            "sizeBytes": e.download.as_ref().and_then(|d| d.size_bytes),
                        })).collect::<Vec<_>>(),
                    }));
                } else {
                    let lang = self.ui.lang();
                    self.ui.header(
                        lang.pick("Kiseki 开源字体目录", "Kiseki Open-Source Font Catalog"),
                    );
                    for (entry, installed) in &rows {
                        let mark = if *installed { "✓" } else { "○" };
                        let tier = if entry.core {
                            lang.pick("核心", "core")
                        } else {
                            lang.pick("社区按需", "community")
                        };
                        self.ui.bullet(&format!(
                            "{mark} {:<22} {:<28} [{} · {}]",
                            entry.id, entry.display_name, tier, entry.license
                        ));
                    }
                }
            }
            FontsCommand::Install {
                target,
                version,
                force,
                concurrency,
                mirror,
                dl_base,
                repo,
                manifest,
                checksums,
            } => {
                let effective_dl_base = dl_base.or_else(|| {
                    self.platform
                        .env_var("KISEKI_DL_BASE")
                        .filter(|s| !s.is_empty())
                });
                let effective_mirror = mirror.or_else(|| {
                    self.platform
                        .env_var("KISEKI_MIRROR")
                        .filter(|s| !s.is_empty())
                });
                let fonts = if target.eq_ignore_ascii_case("all") {
                    Vec::new()
                } else if target.eq_ignore_ascii_case("theme") {
                    let state = self.state_or_initial();
                    let loaded =
                        self.load_theme_for_profile(&state.active_theme, state.rendering.profile)?;
                    let theme = self.resolve(&loaded, &state, state.rendering.profile)?;
                    let timeouts = release_net::IoTimeouts::from_env(&self.platform);
                    let mirrors = release_net::build_mirror_origins(
                        effective_dl_base.as_deref(),
                        effective_mirror.as_deref(),
                        &self.platform,
                    );
                    let loopback_only = release_net::is_loopback_only(effective_dl_base.as_deref());
                    let cat = if manifest.is_none() {
                        deps_install::load_effective_font_catalog(
                            &self.platform,
                            &self.paths,
                            &mirrors,
                            loopback_only,
                            timeouts,
                            false,
                            self.dry_run,
                        )
                    } else {
                        kiseki_platform::catalog().clone()
                    };
                    let os = self.platform.os();
                    let mut ids = Vec::new();
                    for fam in &theme.typography.families {
                        if let Some(entry) = cat.resolve_id_or_family(fam, os) {
                            if !ids.contains(&entry.id) {
                                ids.push(entry.id.clone());
                            }
                        }
                    }
                    if ids.is_empty() {
                        if self.json {
                            self.emit_json(json!({
                                "ok": true,
                                "target": target,
                                "summary": {
                                    "total": 0,
                                    "installed": 0,
                                    "upToDate": 0,
                                    "planned": 0,
                                    "failed": 0,
                                    "downloadedBytes": 0,
                                    "elapsedMs": 0
                                },
                                "items": []
                            }));
                        } else {
                            self.ui.info(self.ui.lang().pick(
                                "当前主题未声明需要下载的目录字体",
                                "Active theme declares no downloadable catalog fonts",
                            ));
                        }
                        return Ok(());
                    }
                    ids
                } else {
                    vec![target]
                };

                let opts = deps_install::DepsInstallOptions {
                    version: version.or_else(|| {
                        self.platform
                            .env_var("KISEKI_VERSION")
                            .filter(|s| !s.is_empty())
                    }),
                    repo: repo
                        .or_else(|| {
                            self.platform
                                .env_var("KISEKI_REPO")
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| deps_install::DEFAULT_REPO.to_string()),
                    dl_base: effective_dl_base,
                    mirror: effective_mirror,
                    skip_fonts: false,
                    only_fonts: true,
                    only_tools: false,
                    fonts,
                    force,
                    concurrency,
                    manifest_file: manifest,
                    checksums_file: checksums,
                    dry_run: self.dry_run,
                    json: self.json,
                    quiet: self.ui.quiet(),
                    lang: self.ui.lang(),
                };
                self.run_deps_install(opts)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------- migrate
    fn migrate(&mut self, args: MigrateArgs) -> Result<()> {
        let Some(detection) = kiseki_pkg::detect_v1(&self.platform)? else {
            if self.json {
                self.emit_json(json!({ "detected": false }));
            } else {
                self.ui.info(
                    self.ui
                        .lang()
                        .pick("未检测到 v1 旧版安装", "No v1 installation detected"),
                );
            }
            return Ok(());
        };
        let plan = kiseki_pkg::plan_migration(&self.platform, detection)?;
        if args.apply && self.dry_run {
            if self.json {
                self.emit_json(json!({
                    "applied": false,
                    "dryRun": true,
                    "plan": plan.summary(),
                    "backup": plan.backup_dir,
                }));
            } else {
                self.ui.migration_plan(&plan);
                self.ui.info(self.ui.lang().pick(
                    "预览变更（未写入）：跳过迁移执行",
                    "Dry-run preview (not written): skipping migration execution",
                ));
            }
        } else if args.apply {
            let report = plan.execute_with_options(&self.platform, self.render_only)?;
            self.state = State::load(&self.platform, &self.paths)?;
            if self.json {
                self.emit_json(json!({
                    "applied": true,
                    "backup": report.backup_dir,
                    "removedHooks": report.removed_marker_blocks,
                    "deletedShims": report.deleted_shims,
                    "state": report.state.as_ref().map(state_json),
                }));
            } else {
                self.ui.migration_report(&report);
            }
        } else if self.json {
            self.emit_json(json!({
                "applied": false,
                "plan": plan.summary(),
                "backup": plan.backup_dir,
            }));
        } else {
            self.ui.migration_plan(&plan);
        }
        Ok(())
    }

    // -------------------------------------------------------------- update
    fn resolve_update_channel(
        &self,
        cli_channel: Option<&str>,
        prerelease: bool,
    ) -> Result<UpdateChannel> {
        if prerelease {
            return Ok(UpdateChannel::Beta);
        }
        if let Some(raw) = cli_channel.filter(|s| !s.trim().is_empty()) {
            return raw.parse();
        }
        if let Some(env_raw) = self
            .platform
            .env_var("KISEKI_CHANNEL")
            .filter(|s| !s.trim().is_empty())
        {
            return env_raw.parse();
        }
        Ok(self.config.update_channel)
    }

    fn update(&mut self, args: UpdateArgs) -> Result<()> {
        let lang = self.ui.lang();
        match args.command {
            Some(UpdateCommand::Mute) => {
                self.config.auto_update_check = false;
                self.save_config()?;
                if self.json {
                    self.emit_json(json!({
                        "ok": true,
                        "dryRun": self.dry_run,
                        "autoUpdateCheck": false,
                    }));
                } else {
                    self.ui.success(lang.pick(
                        "已关闭自动更新提示（可随时运行 `kiseki update check` 手动检查）",
                        "Auto update notices disabled (run `kiseki update check` anytime)",
                    ));
                }
                Ok(())
            }
            Some(UpdateCommand::Unmute) => {
                self.config.auto_update_check = true;
                self.save_config()?;
                if self.json {
                    self.emit_json(json!({
                        "ok": true,
                        "dryRun": self.dry_run,
                        "autoUpdateCheck": true,
                    }));
                } else {
                    self.ui.success(lang.pick(
                        "已开启自动更新提示（在 `kiseki status` / `doctor` 显示缓存的新版提醒）",
                        "Auto update notices enabled (`kiseki status` / `doctor` will show cached update notices)",
                    ));
                }
                Ok(())
            }
            Some(UpdateCommand::Channel(ch_args)) => {
                let (binary_path, install_source) =
                    self_update::detect_current_install_source(&self.platform)?;
                let previous = self.config.update_channel;
                let Some(raw_target) = ch_args.channel.as_deref() else {
                    if self.json {
                        self.emit_json(json!({
                            "ok": true,
                            "channel": previous.as_str(),
                            "currentVersion": env!("CARGO_PKG_VERSION"),
                            "installSource": install_source.as_str(),
                            "binaryPath": binary_path,
                            "autoUpdateCheck": self.config.auto_update_check,
                            "hint": install_source.upgrade_hint(lang),
                        }));
                    } else {
                        self.ui.update_channel(
                            previous,
                            None,
                            &install_source,
                            &binary_path,
                            self.config.auto_update_check,
                            self.dry_run,
                        );
                    }
                    return Ok(());
                };

                let chosen: UpdateChannel = raw_target.parse()?;
                if !self.dry_run && self.config.update_channel != chosen {
                    self.config.update_channel = chosen;
                    self.save_config()?;
                }

                if ch_args.apply {
                    let opts = self_update::UpdateOptions {
                        channel: chosen,
                        version: None,
                        repo: ch_args
                            .repo
                            .or(args.repo)
                            .or_else(|| {
                                self.platform
                                    .env_var("KISEKI_REPO")
                                    .filter(|s| !s.is_empty())
                            })
                            .unwrap_or_else(|| release_net::DEFAULT_REPO.to_string()),
                        dl_base: ch_args.dl_base.or(args.dl_base).or_else(|| {
                            self.platform
                                .env_var("KISEKI_DL_BASE")
                                .filter(|s| !s.is_empty())
                        }),
                        mirror: ch_args.mirror.or(args.mirror).or_else(|| {
                            self.platform
                                .env_var("KISEKI_MIRROR")
                                .filter(|s| !s.is_empty())
                        }),
                        check_only: false,
                        force: ch_args.force || args.force,
                        skip_deps: args.skip_deps,
                        with_fonts: args.with_fonts,
                        no_refresh: args.no_refresh,
                        dry_run: self.dry_run,
                        json: self.json,
                        quiet: self.ui.quiet(),
                        lang,
                    };
                    return self.execute_self_update(opts);
                }

                if self.json {
                    self.emit_json(json!({
                        "ok": true,
                        "dryRun": self.dry_run,
                        "previousChannel": previous.as_str(),
                        "channel": chosen.as_str(),
                        "currentVersion": env!("CARGO_PKG_VERSION"),
                        "installSource": install_source.as_str(),
                        "binaryPath": binary_path,
                        "autoUpdateCheck": self.config.auto_update_check,
                        "hint": install_source.upgrade_hint(lang),
                    }));
                } else {
                    self.ui.update_channel(
                        chosen,
                        Some(previous),
                        &install_source,
                        &binary_path,
                        self.config.auto_update_check,
                        self.dry_run,
                    );
                }
                Ok(())
            }
            Some(UpdateCommand::Check(check_args)) => {
                let channel = self.resolve_update_channel(
                    check_args.channel.as_deref().or(args.channel.as_deref()),
                    check_args.prerelease || args.prerelease,
                )?;
                let opts = self_update::UpdateOptions {
                    channel,
                    version: args.version.or_else(|| {
                        self.platform
                            .env_var("KISEKI_VERSION")
                            .filter(|s| !s.is_empty())
                    }),
                    repo: check_args
                        .repo
                        .or(args.repo)
                        .or_else(|| {
                            self.platform
                                .env_var("KISEKI_REPO")
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| release_net::DEFAULT_REPO.to_string()),
                    dl_base: check_args.dl_base.or(args.dl_base).or_else(|| {
                        self.platform
                            .env_var("KISEKI_DL_BASE")
                            .filter(|s| !s.is_empty())
                    }),
                    mirror: check_args.mirror.or(args.mirror).or_else(|| {
                        self.platform
                            .env_var("KISEKI_MIRROR")
                            .filter(|s| !s.is_empty())
                    }),
                    check_only: true,
                    force: args.force,
                    skip_deps: true,
                    with_fonts: false,
                    no_refresh: true,
                    dry_run: self.dry_run,
                    json: self.json,
                    quiet: self.ui.quiet(),
                    lang,
                };
                self.execute_self_update(opts)
            }
            None => {
                let channel =
                    self.resolve_update_channel(args.channel.as_deref(), args.prerelease)?;
                let opts = self_update::UpdateOptions {
                    channel,
                    version: args.version.or_else(|| {
                        self.platform
                            .env_var("KISEKI_VERSION")
                            .filter(|s| !s.is_empty())
                    }),
                    repo: args
                        .repo
                        .or_else(|| {
                            self.platform
                                .env_var("KISEKI_REPO")
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| release_net::DEFAULT_REPO.to_string()),
                    dl_base: args.dl_base.or_else(|| {
                        self.platform
                            .env_var("KISEKI_DL_BASE")
                            .filter(|s| !s.is_empty())
                    }),
                    mirror: args.mirror.or_else(|| {
                        self.platform
                            .env_var("KISEKI_MIRROR")
                            .filter(|s| !s.is_empty())
                    }),
                    check_only: args.check,
                    force: args.force,
                    skip_deps: args.skip_deps,
                    with_fonts: args.with_fonts,
                    no_refresh: args.no_refresh,
                    dry_run: self.dry_run,
                    json: self.json,
                    quiet: self.ui.quiet(),
                    lang,
                };
                self.execute_self_update(opts)
            }
        }
    }

    fn execute_self_update(&mut self, opts: self_update::UpdateOptions) -> Result<()> {
        let report = self_update::run_self_update(&self.platform, &self.paths, &opts)?;
        if self.json {
            self.emit_json(serde_json::to_value(&report).unwrap_or_else(|_| json!({})));
        } else {
            self.ui.update_report(&report);
        }
        if !report.ok {
            let err_msg = report
                .hint
                .unwrap_or_else(|| format!("update did not complete (status: {})", report.status));
            return Err(KisekiError::other(err_msg));
        }
        Ok(())
    }

    fn post_update(&mut self) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        // Refresh any bundled official themes whose embedded version advanced.
        let _ = self.library.materialize_official(&self.platform)?;
        // Recompile and re-apply the current active state verbatim (preserving
        // unlocked font overrides, composition, bg opacity, and profile).
        let Some(state) = self.state.clone() else {
            return Ok(());
        };
        let profile = state.rendering.profile;
        let loaded = self.load_theme_for_profile(&state.active_theme, profile)?;
        let _ = self.apply(&loaded, state, profile, "post-update", None, false)?;
        Ok(())
    }

    // ----------------------------------------------------------- uninstall
    fn uninstall(&mut self, args: UninstallArgs) -> Result<()> {
        let state = self.state_or_initial();
        let mut plans = Vec::new();
        for adapter in self.registry.iter() {
            let detection = adapter.detect(self.env(), &self.platform)?;
            if detection.installed || detection.config_path.is_some() {
                plans.push(adapter.plan_unhook(&detection, &self.paths)?);
            }
        }
        let manager = TransactionManager::new(&self.platform, AdapterRegistry::standard());
        let report = manager.apply_unhooks(&state, plans, "uninstall", self.dry_run)?;

        // A read-only or failed host unhook means the host still references
        // Kiseki. Deleting `generated/`, the journals or the WT baseline would
        // remove the only way to finish the uninstall after fixing permissions.
        let incomplete = report.targets.iter().any(|target| {
            matches!(
                target.status,
                TargetStatus::RenderOnly | TargetStatus::RolledBack | TargetStatus::Failed
            )
        });
        if incomplete && !self.dry_run {
            self.ui.warn(self.ui.lang().pick(
                "部分宿主文件未能撤销挂载，已保留恢复产物（generated/、journal/、wt-baseline.json）——请修复权限后重新运行 `kiseki uninstall`",
                "some host files could not be unhooked; recovery artifacts (generated/, journal/, wt-baseline.json) were kept — fix the permissions and re-run `kiseki uninstall`",
            ));
        }

        if !self.dry_run {
            self.platform.remove_file(&self.paths.state_file())?;
            self.platform.remove_file(&self.paths.gen_file())?;
            self.platform.remove_file(&self.paths.config_file())?;
            self.platform
                .remove_file(&self.paths.preview_recovery_file())?;
            self.platform.remove_file(&self.paths.preview_lock_file())?;
            self.platform
                .remove_file(&self.paths.config_dir().join("appearance"))?;
            self.platform
                .remove_file(&self.paths.config_dir().join("agent-sessions.json"))?;
            remove_dir_all(&self.paths.config_dir().join("agent-switch-restore"))?;
            if !incomplete {
                remove_dir_all(&self.paths.generated_dir())?;
                remove_dir_all(&self.paths.vendor_zsh())?;
                for tool in deps::TOOLS.iter().filter(|tool| tool.installer_asset) {
                    let bin_path = deps::installed_binary_path(&self.platform, tool.id);
                    self.platform.remove_file(&bin_path)?;
                    let mut receipt = bin_path.into_os_string();
                    receipt.push(".asset-sha256");
                    let _ = self.platform.remove_file(Path::new(&receipt));
                }
            }
            remove_dir_all(&self.paths.preview_dir())?;
            if args.purge && !incomplete {
                remove_dir_all(self.paths.data_dir())?;
                remove_dir_all(self.paths.cache_dir())?;
            }
            let _ = self_update::cleanup_current_stale_old_binary();
            self.state = None;
        }
        let purged = args.purge && !incomplete;
        if self.json {
            self.emit_json(json!({
                "purged": purged,
                "incomplete": incomplete,
                "transaction": transaction_json(&report),
            }));
        } else {
            self.ui.uninstall(&report, purged, incomplete);
        }
        Ok(())
    }

    // ---------------------------------------------------------- shell-init
    fn shell_init(&mut self, shell: &str) -> Result<()> {
        let shell = kiseki_compiler::ShellKind::parse(shell).ok_or_else(|| {
            KisekiError::other(self.ui.lang().pick(
                "shell 必须为 zsh、bash、fish 或 pwsh",
                "shell must be zsh, bash, fish or pwsh",
            ))
        })?;
        let script = kiseki_compiler::shell_init_script(
            shell,
            self.paths.config_dir(),
            self.config.shell_aliases,
        );
        if self.json {
            self.emit_json(json!({ "shell": shell.as_str(), "script": script }));
        } else {
            print!("{script}");
            std::io::stdout()
                .flush()
                .map_err(|error| KisekiError::io("stdout", error))?;
        }
        Ok(())
    }

    fn completions(&mut self, shell: &str) -> Result<()> {
        let generator = match shell.to_ascii_lowercase().as_str() {
            "bash" => clap_complete::Shell::Bash,
            "zsh" => clap_complete::Shell::Zsh,
            "fish" => clap_complete::Shell::Fish,
            "powershell" | "pwsh" => clap_complete::Shell::PowerShell,
            "elvish" => clap_complete::Shell::Elvish,
            other => {
                return Err(KisekiError::other(format!(
                    "unsupported shell {other:?}; expected bash|zsh|fish|powershell|elvish"
                )))
            }
        };
        let mut buffer = Vec::new();
        let mut cmd = help_i18n::localize_command(Cli::command(), self.ui.lang());
        clap_complete::generate(generator, &mut cmd, "kiseki", &mut buffer);
        let mut script = String::from_utf8_lossy(&buffer).into_owned();
        if matches!(generator, clap_complete::Shell::PowerShell) {
            script = make_powershell_completions_ascii_safe(&script);
        }
        if self.json {
            self.emit_json(json!({
                "shell": shell,
                "script": script,
            }));
        } else {
            let mut stdout = std::io::stdout();
            stdout
                .write_all(script.as_bytes())
                .map_err(|error| KisekiError::io("stdout", error))?;
            stdout
                .flush()
                .map_err(|error| KisekiError::io("stdout", error))?;
        }
        Ok(())
    }

    fn fetch(&mut self) -> Result<()> {
        let config = self
            .paths
            .generated(kiseki_compiler::artifact_names::FASTFETCH);
        if !self.platform.exists(&config) {
            return Err(KisekiError::other(self.ui.lang().pick(
                "尚未生成 fastfetch 配置；请先运行 `kiseki use <主题>`",
                "no generated fastfetch config yet; run `kiseki use <theme>` first",
            )));
        }
        let Some(binary) = deps::executable(&self.platform, "fastfetch") else {
            if self.json {
                self.emit_json(json!({ "installed": false, "config": config }));
            } else {
                self.ui.warn(self.ui.lang().pick(
                    "未安装 fastfetch（可运行 `kiseki deps install` 安装）",
                    "fastfetch is not installed (run `kiseki deps install` to install it)",
                ));
                self.ui.bullet(&config.display().to_string());
            }
            return Ok(());
        };
        if self.json {
            let output = self.platform.run(
                &binary.to_string_lossy(),
                &["--config", &config.to_string_lossy()],
            )?;
            self.emit_json(json!({
                "status": output.status,
                "stdout": output.stdout,
                "stderr": output.stderr,
            }));
            return Ok(());
        }
        // Interactive TTY: replace the process via `exec` on Unix so Fastfetch
        // inherits the real TTY (full TrueColor) AND real parent shell (`zsh`
        // instead of `kiseki`).
        let _ = std::io::stdout().flush();
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let err = std::process::Command::new(&binary)
                .args(["--config", &config.to_string_lossy()])
                .exec();
            Err(KisekiError::io(binary, err))
        }
        #[cfg(not(unix))]
        {
            let status = std::process::Command::new(&binary)
                .args(["--config", &config.to_string_lossy()])
                .status()
                .map_err(|error| KisekiError::io(&binary, error))?;
            if !status.success() {
                return Err(KisekiError::other(format!(
                    "fastfetch exited with {}",
                    status.code().unwrap_or(-1)
                )));
            }
            Ok(())
        }
    }

    fn exec_fastfetch_interactive(&self) -> Result<()> {
        let config = self
            .paths
            .generated(kiseki_compiler::artifact_names::FASTFETCH);
        if !self.platform.exists(&config) {
            return Ok(());
        }
        let Some(binary) = deps::executable(&self.platform, "fastfetch") else {
            return Ok(());
        };
        println!();
        let _ = std::io::stdout().flush();
        // Run as a regular child process on every OS (instead of Unix `exec()`)
        // so post-switch hints, deferred warnings, and apply checks run identically
        // across macOS, Linux, and Windows.
        let _ = std::process::Command::new(&binary)
            .args(["--config", &config.to_string_lossy()])
            .status();
        Ok(())
    }

    fn detect_all(&self) -> Vec<(String, DetectionReport)> {
        let options = PlanOptions::default();
        self.registry
            .detect_all(self.env(), &self.platform, &options)
            .into_iter()
            .filter_map(|(id, result)| result.ok().map(|detection| (id, detection)))
            .collect()
    }

    fn build_picker_items(&self, entries: &[ThemeEntry]) -> Vec<PickerItem> {
        let lang = self.ui.lang();
        let alt_lang = lang.pick(Lang::En, Lang::Zh);
        entries
            .iter()
            .map(|entry| {
                let is_active = self.state.as_ref().is_some_and(|state| {
                    state.active_theme == entry.id
                        || (state.agent.mode == AgentSlotMode::Independent
                            && state.agent.active_theme.as_ref() == Some(&entry.id))
                });
                let display_name = entry.name_for(lang);
                let alt_name = entry.name_for(alt_lang);
                let mut item = PickerItem::new(entry.id.as_str(), display_name)
                    .with_appearance(entry.appearance)
                    .with_category(entry.category)
                    .with_tuned_for(entry.tuned_for.clone())
                    .with_version(entry.version.clone())
                    .with_has_preview(
                        entry.preview_path.is_some() || entry.source == ThemeSource::Bundled,
                    )
                    .active(is_active);
                if !alt_name.is_empty() && alt_name != display_name {
                    item = item.with_name_alt(alt_name);
                }
                if let Some(tagline) = entry.tagline_for(lang) {
                    item = item.with_subtitle(tagline);
                    if let Some(alt_tagline) = entry.tagline_for(alt_lang) {
                        if alt_tagline != tagline {
                            item = item.with_subtitle_alt(alt_tagline);
                        }
                    }
                }
                if entry.source == ThemeSource::Bundled {
                    item = item.with_badge(lang.pick("内置", "built-in"));
                }
                // Read-only: launching `kiseki init` and pressing Esc must
                // write nothing, so never materialise a bundled pack here.
                if let Ok(pack) = self.library.load_pack_readonly(&entry.id) {
                    let authors = pack
                        .manifest
                        .authors
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if !authors.is_empty() {
                        item = item.with_author(authors);
                    }
                    if !pack.manifest.license.is_empty() {
                        item = item.with_license(pack.manifest.license.clone());
                    }
                    let atm = pack.tokens.atmosphere.as_ref();
                    let has_wallpaper = atm.and_then(|a| a.wallpaper.as_ref()).is_some();
                    let has_shader = atm
                        .and_then(|a| a.shader.as_ref())
                        .is_some_and(|s| s.has_shader());
                    item = item.with_capabilities(has_wallpaper, has_shader);
                    let resolved = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
                    item = item.with_swatch(ui::swatch_from_resolved(&resolved));
                    if entry.category != ThemeCategory::Terminal || pack.tokens.agent.is_some() {
                        let rgb = |c: kiseki_types::Color| (c.r(), c.g(), c.b());
                        item = item.with_agent_preview(AgentPreviewInfo {
                            transparent: resolved.effective_agent_surface.is_transparent(),
                            assistant: rgb(resolved.agent.assistant_accent),
                            heading: rgb(resolved.markdown.heading),
                            code: rgb(resolved.markdown.code),
                            diff_add: rgb(resolved.diff.add_fg),
                            diff_del: rgb(resolved.diff.delete_fg),
                            thinking: rgb(resolved.agent.thinking_fg),
                            permission: rgb(resolved.agent.permission_accent),
                        });
                    }
                }
                item
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UseTarget {
    Terminal,
    Agent,
    All,
}

fn composition_from_state(comp: &CompositionState) -> Composition {
    Composition {
        palette: comp.palette.clone(),
        syntax: comp.syntax.clone(),
        atmosphere: comp.atmosphere.clone(),
        typography: comp.typography.clone(),
        overrides: comp.overrides.clone(),
    }
}

fn agent_capability_note(id: &str, lang: Lang) -> &'static str {
    match (id, lang) {
        ("claude-code", Lang::Zh) => {
            "原生 JSON · 41 个 override 键 · 自动写 settings.json theme · 透底走 dark-ansi/light-ansi"
        }
        ("claude-code", Lang::En) => {
            "Native JSON · 41 override keys · auto-writes settings.json theme · transparent via dark-ansi/light-ansi"
        }
        ("opencode", Lang::Zh) => {
            "原生 JSON · 52 键全语义 Markdown/Diff · 自动写 tui.json theme · 透底走 \"none\""
        }
        ("opencode", Lang::En) => {
            "Native JSON · all 52 semantic Markdown/Diff keys · auto-writes tui.json theme · transparent via \"none\""
        }
        ("codex", Lang::Zh) => {
            "TextMate .tmTheme · 语法 + Diff + codex.accent + 10 个 status-* scope · 自动写 [tui] theme"
        }
        ("codex", Lang::En) => {
            "TextMate .tmTheme · syntax + diff + codex.accent + 10 status-* scopes · auto-writes [tui] theme"
        }
        ("pi", Lang::Zh) => {
            "原生 JSON · 56 键 · 自动写 settings.json theme · \"\" 全透底 · 热重载"
        }
        ("pi", Lang::En) => {
            "Native JSON · 56 keys · auto-writes settings.json theme · full \"\" transparency · hot reload"
        }
        ("stepcode", Lang::Zh) => {
            "Pi 兼容 JSON · 57 键 · 自动写 settings.json theme · \"\" 全透底 · 热重载"
        }
        ("stepcode", Lang::En) => {
            "Pi-compatible JSON · 57 keys · auto-writes settings.json theme · full \"\" transparency · hot reload"
        }
        ("gemini-cli", Lang::Zh) => {
            "无损补丁 ~/.gemini/settings.json · 自动激活 · 透底需 ui.useBackgroundColor=false"
        }
        ("gemini-cli", Lang::En) => {
            "Lossless patch of ~/.gemini/settings.json · auto-activates · transparency needs ui.useBackgroundColor=false"
        }
        ("qwen-code", Lang::Zh) => {
            "原生 ui.customThemes.Kiseki · 自动激活 · 13 键 + DiffModified"
        }
        ("qwen-code", Lang::En) => {
            "Native ui.customThemes.Kiseki · auto-activates · 13 keys + DiffModified"
        }
        ("qoder", Lang::Zh) => {
            "原生 ui.customThemes.Kiseki · 自动激活 · 扁平键 + 嵌套语义键 · 背景自动透底"
        }
        ("qoder", Lang::En) => {
            "Native ui.customThemes.Kiseki · auto-activates · flat + nested semantic keys · background auto-transparent"
        }
        ("crush", Lang::Zh) => {
            "原生扁平 palette 56 键 · 自动写 options.tui.active_theme · 透底走 options.tui.transparent"
        }
        ("crush", Lang::En) => {
            "Native flat 56-key palette · auto-writes options.tui.active_theme · transparency via options.tui.transparent"
        }
        ("kimi", Lang::Zh) => {
            "原生 JSON 19 键 · 自动写 tui.toml theme · 无热重载，需 /reload-tui"
        }
        ("kimi", Lang::En) => {
            "Native JSON 19 keys · auto-writes tui.toml theme · no hot reload, needs /reload-tui"
        }
        ("minimax-code", Lang::Zh) => {
            "原生 JSON 20+13 键 · 自动写 tui-settings.json theme · 不支持透底"
        }
        ("minimax-code", Lang::En) => {
            "Native JSON 20+13 keys · auto-writes tui-settings.json theme · transparency unsupported"
        }
        ("agy", Lang::Zh) => {
            "v1.6.1+ 原生 JSON · 23 个界面色 + 13 个语法色 · 自动写 colorScheme · 热重载"
        }
        ("agy", Lang::En) => {
            "v1.6.1+ native JSON · 23 UI + 13 syntax colors · auto-writes colorScheme · hot reload"
        }
        ("copilot", Lang::Zh) => {
            "使用 /theme default · theme 为闭合枚举，上游无自定义主题"
        }
        ("copilot", Lang::En) => {
            "Use /theme default · theme is a closed enum, no upstream custom themes"
        }
        (_, Lang::Zh) => "Coding Agent 主题产物",
        (_, Lang::En) => "Coding Agent theme drop-in",
    }
}

const DEPS_CACHE_VERSION: u32 = 2;

#[derive(Debug, Default, Serialize, Deserialize)]
struct DepsCache {
    version: u32,
    #[serde(default)]
    versions: BTreeMap<String, CachedBinaryVersion>,
    #[serde(default)]
    prompt_compat: BTreeMap<String, CachedPromptCompat>,
    #[serde(default)]
    ghostty_validate: Option<CachedGhosttyValidation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedGhosttyValidation {
    binary_path: String,
    binary_len: u64,
    binary_mtime_secs: u64,
    binary_mtime_nanos: u32,
    config_path: String,
    config_len: u64,
    config_mtime_secs: u64,
    config_mtime_nanos: u32,
    referenced_files: Vec<CachedFileStamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CachedFileStamp {
    path: String,
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedBinaryVersion {
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    binary_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedPromptCompat {
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    api: u64,
    segments: Vec<Vec<String>>,
    compatible: bool,
}

fn unquote_ghostty_path(raw: &str) -> PathBuf {
    let mut s = raw.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        s = inner;
    }
    let s = s.strip_prefix('?').unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            } else {
                out.push('\\');
            }
        } else {
            out.push(ch);
        }
    }
    PathBuf::from(out)
}

fn ghostty_referenced_file_stamps(ghostty_conf: &Path) -> Option<Vec<CachedFileStamp>> {
    let content = std::fs::read_to_string(ghostty_conf).ok()?;
    let mut stamps = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key != "custom-shader" && key != "background-image" {
            continue;
        }
        if value.trim().is_empty() {
            continue;
        }
        let path = unquote_ghostty_path(value);
        let (len, mtime_secs, mtime_nanos) = binary_stamp(&path)?;
        stamps.push(CachedFileStamp {
            path: path.to_string_lossy().into_owned(),
            len,
            mtime_secs,
            mtime_nanos,
        });
    }
    Some(stamps)
}

fn binary_stamp(path: &Path) -> Option<(u64, u64, u32)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let duration = modified.duration_since(UNIX_EPOCH).ok()?;
    Some((metadata.len(), duration.as_secs(), duration.subsec_nanos()))
}

fn emit_json(value: serde_json::Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
    );
}

fn diagnostic_json(diagnostic: &Diagnostic) -> serde_json::Value {
    json!({
        "severity": diagnostic.severity.as_str(),
        "code": diagnostic.code,
        "message": diagnostic.message,
        "hint": diagnostic.hint,
    })
}

fn state_json(state: &State) -> serde_json::Value {
    json!({
        "schemaVersion": state.schema_version,
        "generation": state.generation,
        "activeTheme": state.active_theme,
        "appearanceMode": match state.appearance_mode {
            AppearanceMode::Manual => "manual",
            AppearanceMode::Auto => "auto",
        },
        "composition": composition_json(state),
        "rendering": {
            "profile": state.rendering.profile.as_str(),
            "bgOpacityOverride": state.rendering.bg_opacity_override,
        },
        "typography": {
            "locked": state.typography.locked,
            "styleOverride": state.typography.style_override,
            "sizeOverridePt": state.typography.size_override_pt,
        },
        "agent": {
            "mode": state.agent.mode.as_str(),
            "activeTheme": state.agent.active_theme,
            "effectiveTheme": state.agent.effective_theme(&state.active_theme),
            "surfaceMode": state.agent.surface_mode.as_str(),
            "profile": state.agent.rendering.profile.as_str(),
        },
        "updatedAt": state.updated_at,
    })
}

fn composition_json(state: &State) -> serde_json::Value {
    json!({
        "palette": state.composition.palette.as_ref().map(|id| id.as_str()),
        "syntax": state.composition.syntax.as_ref().map(|id| id.as_str()),
        "atmosphere": state.composition.atmosphere.as_ref().map(|id| id.as_str()),
        "typography": state.composition.typography.as_ref().map(|id| id.as_str()),
        "overrides": state.composition.overrides.as_ref().map(|id| id.as_str()),
    })
}

fn env_json(env: &EnvContext) -> serde_json::Value {
    json!({
        "os": env.os.as_str(),
        "terminal": env.current_terminal,
        "isSsh": env.is_ssh,
        "isWsl": env.is_wsl,
        "multiplexer": env.multiplexer.map(|mux| mux.as_str()),
        "powerSource": env.power_source.as_str(),
        "systemAppearance": env.system_appearance.as_str(),
        "renderOnly": env.render_only,
    })
}

fn theme_json(theme: &ResolvedTheme) -> serde_json::Value {
    let available: Vec<&str> = theme
        .available_profiles()
        .into_iter()
        .map(RenderingProfile::as_str)
        .collect();
    let declared: Vec<&str> = theme
        .declared_shader_profiles
        .iter()
        .map(|p| p.as_str())
        .collect();
    json!({
        "id": theme.id,
        "name": theme.name,
        "appearance": theme.appearance.as_str(),
        "category": theme.category.as_str(),
        "tunedFor": theme.tuned_for,
        "effectiveAgentSurface": theme.effective_agent_surface.as_str(),
        "profile": theme.profile.as_str(),
        "requestedProfile": theme.requested_profile.as_str(),
        "defaultProfile": theme.default_profile.as_str(),
        "declaredShaderProfiles": declared,
        "availableProfiles": available,
        "shaderEnabled": theme.shader_enabled,
        "wallpaperOpacity": theme.wallpaper_opacity,
        "windowOpacity": theme.window_opacity,
        "base": theme.palette.surfaces.base.to_hex(),
        "foreground": theme.palette.text.primary.to_hex(),
        "accent": theme.palette.accents.primary.to_hex(),
    })
}

fn check_apply_results(report: &TransactionReport, lang: Lang) -> Result<()> {
    let failures: Vec<_> = report
        .targets
        .iter()
        .filter(|target| target.status.is_failure())
        .map(|target| {
            format!(
                "{} ({}): {}",
                target.target.display(),
                target.status.as_str(),
                target.notes.join(", ")
            )
        })
        .collect();
    if failures.is_empty() {
        return Ok(());
    }
    Err(KisekiError::other(format!(
        "{}: {}",
        lang.pick("部分目标写入失败", "could not apply every target"),
        failures.join("; ")
    )))
}

fn transaction_json(report: &TransactionReport) -> serde_json::Value {
    json!({
        "txId": report.tx_id,
        "dryRun": report.dry_run,
        "renderOnly": report.render_only,
        "generation": report.state.generation,
        "targets": report.targets.iter().map(|target| json!({
            "adapter": target.adapter,
            "target": target.target,
            "status": target.status.as_str(),
            "notes": target.notes,
        })).collect::<Vec<_>>(),
        "diagnostics": report.diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>(),
        "reload": report.reload.iter().map(|(adapter, detail)| json!({
            "adapter": adapter,
            "detail": detail,
        })).collect::<Vec<_>>(),
    })
}

fn theme_entry_json(entry: &ThemeEntry) -> serde_json::Value {
    json!({
        "id": entry.id,
        "name": entry.name,
        "nameI18n": entry.name_i18n,
        "version": entry.version,
        "appearance": entry.appearance.as_str(),
        "category": entry.category.as_str(),
        "tunedFor": entry.tuned_for,
        "source": entry.source.as_str(),
        "tagline": entry.tagline,
        "taglineI18n": entry.tagline_i18n,
        "layers": entry.layers,
        "root": entry.root,
    })
}

fn journal_json(summary: &JournalSummary) -> serde_json::Value {
    json!({
        "txId": summary.tx_id,
        "createdAt": summary.created_at,
        "command": summary.command,
        "theme": summary.theme,
        "profile": summary.profile.as_str(),
        "entries": summary.entries,
        "path": summary.path,
    })
}

fn remove_dir_all(path: &std::path::Path) -> Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(KisekiError::io(path, error)),
    }
}

/// Rewrites non-ASCII single-quoted tooltip literals in `clap_complete`'s
/// PowerShell completion script into pure-ASCII `[char]0xXXXX` concatenations.
///
/// Without this, loading a UTF-8-without-BOM completion file in Windows
/// PowerShell 5.1 under an ANSI/GBK system codepage corrupts multi-byte UTF-8
/// tooltip bytes into the closing `'`, causing parse failures.
fn make_powershell_completions_ascii_safe(script: &str) -> String {
    let mut out = String::with_capacity(script.len());
    for line in script.split_inclusive('\n') {
        if line.is_ascii() {
            out.push_str(line);
            continue;
        }
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                let mut literal = String::new();
                while let Some(next) = chars.next() {
                    if next == '\'' {
                        if chars.peek() == Some(&'\'') {
                            chars.next();
                            literal.push('\'');
                        } else {
                            break;
                        }
                    } else {
                        literal.push(next);
                    }
                }
                out.push_str(&kiseki_compiler::escape::powershell_ascii_string(&literal));
            } else if ch == '#' {
                out.push(ch);
                for rest in chars.by_ref() {
                    if rest.is_ascii() {
                        out.push(rest);
                    }
                }
            } else if ch.is_ascii() {
                out.push(ch);
            }
        }
    }
    out
}
