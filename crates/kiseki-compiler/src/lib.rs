//! Deterministic compilation from a [`ResolvedTheme`] to an [`ArtifactMap`].
//!
//! This crate is a pure function library. It never reads or writes the host
//! filesystem and never spawns a process; the caller supplies every external
//! input (shader templates, logo text, resolved font families, the config
//! directory used for absolute references). That makes the whole pipeline
//! unit-testable and byte-for-byte reproducible.

pub mod alacritty;
pub mod apple_terminal;
pub mod artifact;
pub mod escape;
pub mod fastfetch;
pub mod ghostty;
pub mod iterm2;
pub mod kitty;
pub mod marker;
pub mod parity;
pub mod prompt;
pub mod shell;
pub mod tier2;
pub mod wezterm;
pub mod windows_terminal;
pub mod zsh_assets;

use std::path::PathBuf;

use kiseki_schema::ResolvedTheme;
use kiseki_types::{
    Diagnostic, DiagnosticReport, KisekiError, PromptPolicy, PromptToolchainConfig, Result,
};

pub use artifact::names as artifact_names;
pub use artifact::{ArtifactMap, ArtifactPath};
pub use shell::ShellKind;
pub use windows_terminal::{WtAgentProfilePayload, WtVisualPayload};

/// Optional CoreText point-size conversion for a theme's default font.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MacOsFontScale(Option<f64>);

impl MacOsFontScale {
    fn points(self, size: f64) -> f64 {
        self.0
            .map_or(size, |scale| (size * scale * 2.0).round() / 2.0)
    }
}

impl From<Option<f64>> for MacOsFontScale {
    fn from(scale: Option<f64>) -> Self {
        Self(scale.map(|value| {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                kiseki_types::DEFAULT_MACOS_DPI_SCALE
            }
        }))
    }
}

// Existing compiler callers can still opt into the default conversion with `true`.
impl From<bool> for MacOsFontScale {
    fn from(enabled: bool) -> Self {
        Self(enabled.then_some(kiseki_types::DEFAULT_MACOS_DPI_SCALE))
    }
}

/// Everything outside the theme that affects the compiled bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct CompileOptions {
    /// `<kiseki_config>`; generated files reference it with absolute paths.
    pub config_dir: PathBuf,
    /// Directory containing `manifest.json`, `tokens.json`, `assets/` and
    /// `shaders/` for this theme.
    pub theme_root: PathBuf,
    /// Directory that supplies the L3 atmosphere assets (wallpaper, shaders)
    /// when `kiseki compose --atmosphere` donates them. Defaults to
    /// [`Self::theme_root`].
    pub atmosphere_dir: Option<PathBuf>,
    /// Directory that supplies the L5 overrides assets (logo). Defaults to
    /// [`Self::theme_root`].
    pub overrides_dir: Option<PathBuf>,
    /// Directory for the standalone Windows installer's private executables.
    pub windows_vendor_bin: Option<PathBuf>,
    /// How prompt artefacts should be produced.
    pub prompt_policy: PromptPolicy,
    /// Prompt toolchain selection (defaults to Tier 1 + Tier 2).
    pub prompt_toolchains: PromptToolchainConfig,
    /// Whether opt-in `theme` / `themes` aliases are added to shell artefacts.
    pub aliases: bool,
    /// Concrete font families to write into terminal configs. Empty means
    /// "use the theme's declared families verbatim".
    pub font_families: Vec<String>,
    /// Scale theme default point sizes to macOS CoreText, rounded to 0.5pt.
    pub macos_font_scale: MacOsFontScale,
    /// Host vertical coordinate origin for compiled Ghostty GLSL shaders.
    ///
    /// Defaults to [`kiseki_shader::GlslYOrigin::TopLeft`] (macOS Metal); set
    /// to [`kiseki_shader::GlslYOrigin::BottomLeft`] on Linux OpenGL so Kiseki
    /// injects the automatic top-left coordinate bridge.
    pub glsl_y_origin: kiseki_shader::GlslYOrigin,
    /// Skip redundant `naga` validation inside `compile` when the caller
    /// already validated the exact `(theme, profile)` shader templates.
    pub skip_shader_validation: bool,
    /// Directory containing the independent Coding Agent theme pack when the
    /// agent slot differs from the terminal slot. Defaults to [`Self::theme_root`].
    pub agent_theme_root: Option<PathBuf>,
    /// Directory that supplies L3 atmosphere assets (wallpaper, shaders) for
    /// the independent Coding Agent slot. Defaults to [`Self::agent_theme_root`].
    pub agent_atmosphere_dir: Option<PathBuf>,
    /// Resolved font families for the independent Coding Agent theme. Empty
    /// falls back to the agent theme's declared typography families.
    pub agent_font_families: Vec<String>,
    /// Whether opt-in Coding Agent shell auto-switch wrappers (`kiseki agent switch on`)
    /// are emitted into `generated/env.*`.
    pub agent_auto_switch: bool,
    /// Opted-in Coding Agent IDs wrapped when `agent_auto_switch` is true.
    pub agent_switch_targets: Vec<String>,
}

impl CompileOptions {
    pub fn new(config_dir: impl Into<PathBuf>, theme_root: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            theme_root: theme_root.into(),
            atmosphere_dir: None,
            overrides_dir: None,
            windows_vendor_bin: None,
            prompt_policy: PromptPolicy::ManagedTemplate,
            prompt_toolchains: PromptToolchainConfig::default(),
            aliases: false,
            font_families: Vec::new(),
            macos_font_scale: MacOsFontScale::default(),
            glsl_y_origin: kiseki_shader::GlslYOrigin::TopLeft,
            skip_shader_validation: false,
            agent_theme_root: None,
            agent_atmosphere_dir: None,
            agent_font_families: Vec::new(),
            agent_auto_switch: false,
            agent_switch_targets: Vec::new(),
        }
    }

    pub fn with_skip_shader_validation(mut self, skip: bool) -> Self {
        self.skip_shader_validation = skip;
        self
    }

    pub fn with_agent_theme_root(mut self, dir: Option<PathBuf>) -> Self {
        self.agent_theme_root = dir;
        self
    }

    pub fn with_agent_atmosphere_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.agent_atmosphere_dir = dir;
        self
    }

    pub fn with_agent_font_families(mut self, families: Vec<String>) -> Self {
        self.agent_font_families = families;
        self
    }

    pub fn with_agent_auto_switch(mut self, enabled: bool) -> Self {
        self.agent_auto_switch = enabled;
        self
    }

    pub fn with_agent_switch_targets(mut self, targets: Vec<String>) -> Self {
        self.agent_switch_targets = targets;
        self
    }

    pub fn with_macos_font_scale(mut self, scale: impl Into<MacOsFontScale>) -> Self {
        self.macos_font_scale = scale.into();
        self
    }

    pub fn with_glsl_y_origin(mut self, origin: kiseki_shader::GlslYOrigin) -> Self {
        self.glsl_y_origin = origin;
        self
    }

    pub fn with_prompt_policy(mut self, policy: PromptPolicy) -> Self {
        self.prompt_policy = policy;
        self
    }

    pub fn with_prompt_toolchains(mut self, toolchains: PromptToolchainConfig) -> Self {
        self.prompt_toolchains = toolchains;
        self
    }

    pub fn with_aliases(mut self, aliases: bool) -> Self {
        self.aliases = aliases;
        self
    }

    pub fn with_font_families(mut self, families: Vec<String>) -> Self {
        self.font_families = families;
        self
    }

    /// Sets the donor root for L3 atmosphere assets (wallpaper + shaders).
    pub fn with_atmosphere_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.atmosphere_dir = dir;
        self
    }

    /// Sets the donor root for L5 override assets (the fastfetch logo).
    pub fn with_overrides_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.overrides_dir = dir;
        self
    }

    /// Root that owns the wallpaper and shader templates.
    pub fn atmosphere_root(&self) -> &std::path::Path {
        self.atmosphere_dir.as_deref().unwrap_or(&self.theme_root)
    }

    /// Root that owns the logo asset.
    pub fn overrides_root(&self) -> &std::path::Path {
        self.overrides_dir.as_deref().unwrap_or(&self.theme_root)
    }

    /// Root that owns the independent Coding Agent theme's wallpaper and shaders.
    pub fn agent_atmosphere_root(&self) -> &std::path::Path {
        self.agent_atmosphere_dir
            .as_deref()
            .or(self.agent_theme_root.as_deref())
            .unwrap_or(&self.theme_root)
    }

    fn effective_families(&self, theme: &ResolvedTheme) -> Vec<String> {
        if self.font_families.is_empty() {
            theme.typography.families.clone()
        } else {
            self.font_families.clone()
        }
    }

    fn effective_agent_families(&self, agent_theme: &ResolvedTheme) -> Vec<String> {
        if self.agent_font_families.is_empty() {
            agent_theme.typography.families.clone()
        } else {
            self.agent_font_families.clone()
        }
    }
}

/// All external inputs to one compilation.
#[derive(Debug, Clone)]
pub struct CompileInput<'a> {
    pub theme: &'a ResolvedTheme,
    /// Optional independent resolved theme for Coding Agent TUI artefacts (RFC-0007).
    /// Defaults to `theme` when `None`.
    pub agent_theme: Option<&'a ResolvedTheme>,
    pub options: CompileOptions,
    /// Contents of `shaders/live.glsl`, when the theme ships one.
    pub glsl_template: Option<&'a str>,
    /// Contents of `shaders/live.hlsl`, when the theme ships one.
    pub hlsl_template: Option<&'a str>,
    /// Contents of `assets/logo.txt`, when the theme ships one.
    pub logo_text: Option<&'a str>,
    /// Contents of the independent Coding Agent theme's `shaders/live.glsl`.
    pub agent_glsl_template: Option<&'a str>,
    /// Contents of the independent Coding Agent theme's `shaders/live.hlsl`.
    pub agent_hlsl_template: Option<&'a str>,
    /// Contents of the independent Coding Agent theme's `assets/logo.txt`.
    pub agent_logo_text: Option<&'a str>,
}

impl<'a> CompileInput<'a> {
    pub fn new(theme: &'a ResolvedTheme, options: CompileOptions) -> Self {
        Self {
            theme,
            agent_theme: None,
            options,
            glsl_template: None,
            hlsl_template: None,
            logo_text: None,
            agent_glsl_template: None,
            agent_hlsl_template: None,
            agent_logo_text: None,
        }
    }

    pub fn with_agent_theme(mut self, agent_theme: Option<&'a ResolvedTheme>) -> Self {
        self.agent_theme = agent_theme;
        self
    }

    pub fn with_glsl(mut self, template: Option<&'a str>) -> Self {
        self.glsl_template = template;
        self
    }

    pub fn with_hlsl(mut self, template: Option<&'a str>) -> Self {
        self.hlsl_template = template;
        self
    }

    pub fn with_logo(mut self, logo: Option<&'a str>) -> Self {
        self.logo_text = logo;
        self
    }

    pub fn with_agent_glsl(mut self, template: Option<&'a str>) -> Self {
        self.agent_glsl_template = template;
        self
    }

    pub fn with_agent_hlsl(mut self, template: Option<&'a str>) -> Self {
        self.agent_hlsl_template = template;
        self
    }

    pub fn with_agent_logo(mut self, logo: Option<&'a str>) -> Self {
        self.agent_logo_text = logo;
        self
    }
}

/// Compiled artefacts plus non-fatal findings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileOutput {
    pub artifacts: ArtifactMap,
    pub diagnostics: DiagnosticReport,
}

/// Compiles a resolved theme into every generated artefact.
pub fn compile(input: &CompileInput<'_>) -> Result<CompileOutput> {
    let theme = input.theme;
    let options = &input.options;
    let mut artifacts = ArtifactMap::new();
    let mut diagnostics = DiagnosticReport::new();
    let families = options.effective_families(theme);

    let wallpaper = theme
        .wallpaper_path()
        .map(|path| join_relative(options.atmosphere_root(), path));
    let logo_path = logo_path(theme, options, input.logo_text);
    if logo_path.is_none() {
        if let Some(fastfetch) = theme
            .overrides
            .as_ref()
            .and_then(|overrides| overrides.fastfetch.as_ref())
        {
            if fastfetch.logo_path.is_some() {
                diagnostics.push(
                    Diagnostic::warning(
                        "compiler.fastfetch.logo-missing",
                        "theme declares a fastfetch logo but the asset was not loaded; the logo block is omitted",
                    )
                    .with_hint("run `kiseki theme validate <path>` to verify pack assets"),
                );
            }
        }
    }

    // --- shaders ---------------------------------------------------------
    let generated_dir = options.config_dir.join("generated");
    let mut glsl_artifact: Option<PathBuf> = None;
    let mut hlsl_artifact: Option<PathBuf> = None;
    if theme.shader_enabled {
        let glsl_template = if theme.glsl_path().is_some() {
            Some(input.glsl_template.ok_or_else(|| {
                KisekiError::compiler(format!(
                    "theme '{}' declares {} but no GLSL template was loaded",
                    theme.id,
                    theme.glsl_path().unwrap_or_default()
                ))
            })?)
        } else {
            None
        };
        let hlsl_template = if theme.hlsl_path().is_some() {
            Some(input.hlsl_template.ok_or_else(|| {
                KisekiError::compiler(format!(
                    "theme '{}' declares {} but no HLSL template was loaded",
                    theme.id,
                    theme.hlsl_path().unwrap_or_default()
                ))
            })?)
        } else {
            None
        };

        let (glsl_source, hlsl_source) = match (glsl_template, hlsl_template) {
            (Some(glsl_tpl), Some(hlsl_tpl)) if !options.skip_shader_validation => {
                let (glsl_res, hlsl_res) = std::thread::scope(|s| {
                    let g = s.spawn(|| {
                        kiseki_shader::validate_and_compile_glsl(
                            theme,
                            glsl_tpl,
                            options.glsl_y_origin,
                        )
                    });
                    let h = kiseki_shader::validate_and_compile_hlsl(theme, hlsl_tpl);
                    (g.join().expect("GLSL validation thread panicked"), h)
                });
                if glsl_res.0.has_fatal() {
                    return Err(KisekiError::shader(format!(
                        "GLSL template rejected at {}: {}",
                        theme.profile,
                        summarize(&glsl_res.0.diagnostics)
                    )));
                }
                if hlsl_res.0.has_fatal() {
                    return Err(KisekiError::shader(format!(
                        "HLSL template rejected at {}: {}",
                        theme.profile,
                        summarize(&hlsl_res.0.diagnostics)
                    )));
                }
                (Some(glsl_res.1.source), Some(hlsl_res.1.source))
            }
            (glsl_opt, hlsl_opt) => {
                let g = if let Some(template) = glsl_opt {
                    if !options.skip_shader_validation {
                        let (report, program) = kiseki_shader::validate_and_compile_glsl(
                            theme,
                            template,
                            options.glsl_y_origin,
                        );
                        if report.has_fatal() {
                            return Err(KisekiError::shader(format!(
                                "GLSL template rejected at {}: {}",
                                theme.profile,
                                summarize(&report.diagnostics)
                            )));
                        }
                        Some(program.source)
                    } else {
                        Some(
                            kiseki_shader::compile_glsl_for_origin(
                                theme,
                                template,
                                options.glsl_y_origin,
                            )
                            .source,
                        )
                    }
                } else {
                    None
                };
                let h = if let Some(template) = hlsl_opt {
                    if !options.skip_shader_validation {
                        let (report, program) =
                            kiseki_shader::validate_and_compile_hlsl(theme, template);
                        if report.has_fatal() {
                            return Err(KisekiError::shader(format!(
                                "HLSL template rejected at {}: {}",
                                theme.profile,
                                summarize(&report.diagnostics)
                            )));
                        }
                        Some(program.source)
                    } else {
                        Some(kiseki_shader::compile_hlsl_for(theme, template).source)
                    }
                } else {
                    None
                };
                (g, h)
            }
        };

        if let Some(source) = glsl_source {
            artifacts.insert_known(artifact::names::SHADER_GLSL, source);
            glsl_artifact = Some(join_relative(&generated_dir, artifact::names::SHADER_GLSL));
        }
        if let Some(source) = hlsl_source {
            artifacts.insert_known(artifact::names::SHADER_HLSL, source);
            hlsl_artifact = Some(join_relative(&generated_dir, artifact::names::SHADER_HLSL));
        }
    } else {
        diagnostics.push(Diagnostic::info(
            "compiler.shader.disabled",
            format!("profile {} mounts no dynamic shader", theme.profile),
        ));
    }

    let agent_theme = input.agent_theme.unwrap_or(theme);
    let same_agent_theme = std::ptr::eq(agent_theme, theme);

    // --- terminal configs ------------------------------------------------
    let ghostty = ghostty::render_with_scale(
        theme,
        &families,
        wallpaper.as_deref(),
        glsl_artifact.as_deref(),
        options.macos_font_scale,
    )?;
    diagnostics.extend(ghostty::lint(&ghostty));
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_GHOSTTY_CONF, ghostty.clone());
    }
    artifacts.insert_known(artifact::names::GHOSTTY_CONF, ghostty);

    let kitty = kitty::render_with_scale(
        theme,
        &families,
        wallpaper.as_deref(),
        options.macos_font_scale,
    )?;
    diagnostics.extend(kitty::lint(&kitty));
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_KITTY_CONF, kitty.clone());
    }
    artifacts.insert_known(artifact::names::KITTY_CONF, kitty);

    let wezterm = wezterm::render(
        theme,
        &families,
        wallpaper.as_deref(),
        options.macos_font_scale,
    );
    diagnostics.extend(wezterm::lint(&wezterm));
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_WEZTERM_LUA, wezterm.clone());
    }
    artifacts.insert_known(artifact::names::WEZTERM_LUA, wezterm);

    let iterm2 = iterm2::render(
        theme,
        &families,
        wallpaper.as_deref(),
        options.macos_font_scale,
        None,
    )?;
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_ITERM2_VISUAL_JSON, iterm2.clone());
    }
    artifacts.insert_known(artifact::names::ITERM2_DYNAMIC_PROFILE, iterm2);

    let alacritty = alacritty::render(theme, &families, options.macos_font_scale);
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_ALACRITTY_TOML, alacritty.clone());
    }
    artifacts.insert_known(artifact::names::ALACRITTY_TOML, alacritty);

    let apple_terminal = apple_terminal::render(theme, &families, options.macos_font_scale)?;
    artifacts.insert_known(artifact::names::APPLE_TERMINAL_VISUAL, apple_terminal);

    let payload = windows_terminal::build(
        theme,
        &families,
        wallpaper.as_deref(),
        hlsl_artifact.as_deref(),
    );
    diagnostics.extend(payload.lint());
    let wt_visual_json = serde_json::to_string_pretty(&payload)
        .map_err(|error| KisekiError::Json(error.to_string()))?;
    if same_agent_theme {
        artifacts.insert_known(artifact::names::AGENTS_WT_VISUAL, wt_visual_json.clone());
    }
    artifacts.insert_known(artifact::names::WT_VISUAL, wt_visual_json);

    // --- shell environments ---------------------------------------------
    let switch_targets: &[String] = if options.agent_auto_switch {
        &options.agent_switch_targets
    } else {
        &[]
    };
    let zsh = shell::env_zsh_with_agent_switch(
        theme,
        &options.config_dir,
        options.prompt_policy,
        options.aliases,
        switch_targets,
    );
    diagnostics.extend(shell::lint_shell_artifacts(&zsh));
    artifacts.insert_known(artifact::names::ENV_ZSH, zsh);

    let bash = shell::env_bash_with_agent_switch(
        theme,
        &options.config_dir,
        options.prompt_policy,
        options.aliases,
        switch_targets,
    );
    diagnostics.extend(shell::lint_shell_artifacts(&bash));
    artifacts.insert_known(artifact::names::ENV_BASH, bash);

    let fish = shell::env_fish_with_agent_switch(
        theme,
        &options.config_dir,
        options.prompt_policy,
        options.aliases,
        switch_targets,
    );
    diagnostics.extend(shell::lint_shell_artifacts(&fish));
    artifacts.insert_known(artifact::names::ENV_FISH, fish);

    let default_vendor_bin = options.config_dir.join("vendor/bin");
    let vendor_bin = options
        .windows_vendor_bin
        .as_deref()
        .unwrap_or(&default_vendor_bin);
    let ps1 = shell::env_ps1_with_options(
        theme,
        &options.config_dir,
        options.prompt_policy,
        options.aliases,
        vendor_bin,
        switch_targets,
    );
    diagnostics.extend(shell::lint_shell_artifacts(&ps1));
    artifacts.insert_known(artifact::names::ENV_PS1, ps1);

    // --- prompt ----------------------------------------------------------
    match options.prompt_policy {
        PromptPolicy::ManagedTemplate => {}
        PromptPolicy::PaletteOnly => diagnostics.push(Diagnostic::info(
            "compiler.prompt.palette-only",
            "user prompt layout kept; only palette artefacts were written",
        )),
        PromptPolicy::Disabled => diagnostics.push(Diagnostic::info(
            "compiler.prompt.disabled",
            "prompt artefacts disabled by config",
        )),
    }
    for (path, content) in
        prompt::artifacts_with_toolchains(theme, options.prompt_policy, &options.prompt_toolchains)
    {
        artifacts.insert(path, content)?;
    }

    // --- fastfetch -------------------------------------------------------
    let fastfetch = fastfetch::render(theme, logo_path.as_deref());
    artifacts.insert_known(artifact::names::FASTFETCH, fastfetch);

    // --- Tier 2 ecosystem artefacts --------------------------------------
    artifacts.insert_known(artifact::names::NVIM_LUA, tier2::render_neovim(theme));
    artifacts.insert_known(artifact::names::VIM_VIM, tier2::render_vim(theme));
    artifacts.insert_known(artifact::names::HELIX_TOML, tier2::render_helix(theme));
    artifacts.insert_known(artifact::names::TMUX_CONF, tier2::render_tmux(theme));
    artifacts.insert_known(artifact::names::ZELLIJ_KDL, tier2::render_zellij(theme));
    artifacts.insert_known(
        artifact::names::BAT_TMTHEME,
        tier2::render_bat_tmtheme(theme),
    );
    artifacts.insert_known(artifact::names::DELTA_GITCONFIG, tier2::render_delta(theme));
    artifacts.insert_known(artifact::names::LAZYGIT_YML, tier2::render_lazygit(theme));
    artifacts.insert_known(artifact::names::BTOP_THEME, tier2::render_btop(theme));

    // --- Coding Agent TUI artefacts (RFC-0007 §7) ------------------------
    let agent_logo = if same_agent_theme {
        input.logo_text
    } else {
        input.agent_logo_text
    };
    let opencode_json = tier2::render_opencode(agent_theme);
    artifacts.insert_known(artifact::names::OPENCODE_JSON, opencode_json.clone());
    artifacts.insert_known(artifact::names::AGENTS_OPENCODE_JSON, opencode_json);
    artifacts.insert_known(
        artifact::names::AGENTS_CLAUDE_CODE_JSON,
        tier2::render_claude_code(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_CODEX_TMTHEME,
        tier2::render_codex_tmtheme(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_PI_JSON,
        tier2::render_pi(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_PI_HUD_JSON,
        tier2::render_pi_hud_json(agent_theme, agent_logo),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_PI_HUD_TS,
        tier2::render_pi_hud_extension(&options.config_dir),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_GEMINI_CLI_JSON,
        tier2::render_gemini_cli(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_QWEN_CODE_JSON,
        tier2::render_qwen_code(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_QODER_JSON,
        tier2::render_qoder(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_CRUSH_JSON,
        tier2::render_crush(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_AGY_JSON,
        tier2::render_agy(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_KIMI_JSON,
        tier2::render_kimi(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_MINIMAX_CODE_JSON,
        tier2::render_minimax_code(agent_theme),
    );
    artifacts.insert_known(
        artifact::names::AGENTS_STEPCODE_JSON,
        tier2::render_stepcode(agent_theme),
    );

    // --- Coding Agent visual & side-by-side profile artefacts (RFC-0007 §5.3) ---
    if same_agent_theme {
        let wt_agent_payload = windows_terminal::build_agent_profile_from(payload, agent_theme);
        artifacts.insert_known(
            artifact::names::AGENTS_WT_PROFILE_JSON,
            serde_json::to_string_pretty(&wt_agent_payload)
                .map_err(|error| KisekiError::Json(error.to_string()))?,
        );
        let iterm2_agent = iterm2::render_agent_profile(
            agent_theme,
            &families,
            wallpaper.as_deref(),
            options.macos_font_scale,
            None,
        )?;
        artifacts.insert_known(artifact::names::AGENTS_ITERM2_PROFILE_JSON, iterm2_agent);
    } else {
        let agent_families = options.effective_agent_families(agent_theme);
        let agent_wallpaper = agent_theme
            .wallpaper_path()
            .map(|path| join_relative(options.agent_atmosphere_root(), path));
        let mut agent_glsl: Option<PathBuf> = None;
        let mut agent_hlsl: Option<PathBuf> = None;
        if agent_theme.shader_enabled {
            let ag_glsl_tpl = agent_theme.glsl_path().and(input.agent_glsl_template);
            let ag_hlsl_tpl = agent_theme.hlsl_path().and(input.agent_hlsl_template);
            let (ag_g, ag_h) = match (ag_glsl_tpl, ag_hlsl_tpl) {
                (Some(gt), Some(ht)) if !options.skip_shader_validation => {
                    let (gr, hr) = std::thread::scope(|s| {
                        let g = s.spawn(|| {
                            kiseki_shader::validate_and_compile_glsl(
                                agent_theme,
                                gt,
                                options.glsl_y_origin,
                            )
                        });
                        let h = kiseki_shader::validate_and_compile_hlsl(agent_theme, ht);
                        (g.join().expect("Agent GLSL validation thread panicked"), h)
                    });
                    if gr.0.has_fatal() {
                        return Err(KisekiError::shader(format!(
                            "Agent GLSL template rejected at {}: {}",
                            agent_theme.profile,
                            summarize(&gr.0.diagnostics)
                        )));
                    }
                    if hr.0.has_fatal() {
                        return Err(KisekiError::shader(format!(
                            "Agent HLSL template rejected at {}: {}",
                            agent_theme.profile,
                            summarize(&hr.0.diagnostics)
                        )));
                    }
                    (Some(gr.1.source), Some(hr.1.source))
                }
                (g_opt, h_opt) => {
                    let g = if let Some(template) = g_opt {
                        if !options.skip_shader_validation {
                            let (report, program) = kiseki_shader::validate_and_compile_glsl(
                                agent_theme,
                                template,
                                options.glsl_y_origin,
                            );
                            if report.has_fatal() {
                                return Err(KisekiError::shader(format!(
                                    "Agent GLSL template rejected at {}: {}",
                                    agent_theme.profile,
                                    summarize(&report.diagnostics)
                                )));
                            }
                            Some(program.source)
                        } else {
                            Some(
                                kiseki_shader::compile_glsl_for_origin(
                                    agent_theme,
                                    template,
                                    options.glsl_y_origin,
                                )
                                .source,
                            )
                        }
                    } else {
                        None
                    };
                    let h = if let Some(template) = h_opt {
                        if !options.skip_shader_validation {
                            let (report, program) =
                                kiseki_shader::validate_and_compile_hlsl(agent_theme, template);
                            if report.has_fatal() {
                                return Err(KisekiError::shader(format!(
                                    "Agent HLSL template rejected at {}: {}",
                                    agent_theme.profile,
                                    summarize(&report.diagnostics)
                                )));
                            }
                            Some(program.source)
                        } else {
                            Some(kiseki_shader::compile_hlsl_for(agent_theme, template).source)
                        }
                    } else {
                        None
                    };
                    (g, h)
                }
            };
            if let Some(source) = ag_g {
                artifacts.insert_known(artifact::names::AGENTS_SHADER_GLSL, source);
                agent_glsl = Some(join_relative(
                    &generated_dir,
                    artifact::names::AGENTS_SHADER_GLSL,
                ));
            }
            if let Some(source) = ag_h {
                artifacts.insert_known(artifact::names::AGENTS_SHADER_HLSL, source);
                agent_hlsl = Some(join_relative(
                    &generated_dir,
                    artifact::names::AGENTS_SHADER_HLSL,
                ));
            }
        }
        let ghostty_agent = ghostty::render_with_scale(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            agent_glsl.as_deref(),
            options.macos_font_scale,
        )?;
        diagnostics.extend(ghostty::lint(&ghostty_agent));
        artifacts.insert_known(artifact::names::AGENTS_GHOSTTY_CONF, ghostty_agent);

        let alacritty_agent =
            alacritty::render(agent_theme, &agent_families, options.macos_font_scale);
        artifacts.insert_known(artifact::names::AGENTS_ALACRITTY_TOML, alacritty_agent);

        let iterm2_agent_visual = iterm2::render(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            options.macos_font_scale,
            None,
        )?;
        artifacts.insert_known(
            artifact::names::AGENTS_ITERM2_VISUAL_JSON,
            iterm2_agent_visual,
        );

        let wt_agent_visual = windows_terminal::build(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            agent_hlsl.as_deref(),
        );
        diagnostics.extend(wt_agent_visual.lint());
        artifacts.insert_known(
            artifact::names::AGENTS_WT_VISUAL,
            serde_json::to_string_pretty(&wt_agent_visual)
                .map_err(|error| KisekiError::Json(error.to_string()))?,
        );
        let wt_agent_payload =
            windows_terminal::build_agent_profile_from(wt_agent_visual, agent_theme);
        artifacts.insert_known(
            artifact::names::AGENTS_WT_PROFILE_JSON,
            serde_json::to_string_pretty(&wt_agent_payload)
                .map_err(|error| KisekiError::Json(error.to_string()))?,
        );
        let iterm2_agent = iterm2::render_agent_profile(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            options.macos_font_scale,
            None,
        )?;
        artifacts.insert_known(artifact::names::AGENTS_ITERM2_PROFILE_JSON, iterm2_agent);
        let wezterm_agent = wezterm::render(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            options.macos_font_scale,
        );
        artifacts.insert_known(artifact::names::AGENTS_WEZTERM_LUA, wezterm_agent);
        let kitty_agent = kitty::render_with_scale(
            agent_theme,
            &agent_families,
            agent_wallpaper.as_deref(),
            options.macos_font_scale,
        )?;
        artifacts.insert_known(artifact::names::AGENTS_KITTY_CONF, kitty_agent);
    }

    Ok(CompileOutput {
        artifacts,
        diagnostics,
    })
}

fn join_relative(base: &std::path::Path, relative: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in relative.split('/').filter(|segment| !segment.is_empty()) {
        path.push(segment);
    }
    path
}

fn logo_path(
    theme: &ResolvedTheme,
    options: &CompileOptions,
    logo_text: Option<&str>,
) -> Option<PathBuf> {
    logo_text?;
    let declared = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.fastfetch.as_ref())
        .and_then(|fastfetch| fastfetch.logo_path.as_deref())
        .unwrap_or("assets/logo.txt");
    Some(join_relative(options.overrides_root(), declared))
}

fn summarize(diagnostics: &[Diagnostic]) -> String {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_fatal())
        .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Compiles the zero-fork hook for `kiseki shell-init`.
pub fn shell_init_script(shell: ShellKind, config_dir: &std::path::Path, aliases: bool) -> String {
    shell::init_script(shell, config_dir, aliases)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::RenderingProfile;
    use std::path::Path;

    const GLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.glsl");
    const HLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.hlsl");
    const LOGO: &str = include_str!("../../../themes/nerv-eva/assets/logo.txt");

    fn pack() -> ThemePack {
        let mut pack = ThemePack {
            manifest: serde_json::from_str(include_str!("../../../themes/nerv-eva/manifest.json"))
                .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        };
        if let Some(shader) = pack
            .tokens
            .atmosphere
            .as_mut()
            .and_then(|atmosphere| atmosphere.shader.as_mut())
        {
            shader.profiles = vec![
                RenderingProfile::Eco,
                RenderingProfile::Balanced,
                RenderingProfile::Ultra,
            ];
        }
        pack
    }

    fn theme(profile: RenderingProfile) -> ResolvedTheme {
        ResolvedTheme::from_pack(&pack(), profile)
    }

    fn options() -> CompileOptions {
        #[cfg(windows)]
        let (config_dir, theme_root) = (r"C:\Users\zz\.config\kiseki", r"C:\data\themes\nerv-eva");
        #[cfg(not(windows))]
        let (config_dir, theme_root) = ("/home/zz/.config/kiseki", "/data/themes/nerv-eva");
        CompileOptions::new(config_dir, theme_root)
            .with_font_families(vec!["JetBrainsMono Nerd Font".to_string()])
    }

    fn input(profile: RenderingProfile) -> (ResolvedTheme, CompileOptions) {
        (theme(profile), options())
    }

    fn compile_at(profile: RenderingProfile) -> CompileOutput {
        let (theme, options) = input(profile);
        compile(
            &CompileInput::new(&theme, options)
                .with_glsl(Some(GLSL))
                .with_hlsl(Some(HLSL))
                .with_logo(Some(LOGO)),
        )
        .unwrap()
    }

    #[test]
    fn balanced_compiles_every_artifact() {
        let output = compile_at(RenderingProfile::Balanced);
        for path in [
            "ghostty.conf",
            "env.zsh",
            "env.ps1",
            "prompt.omp.json",
            "starship-palette.toml",
            "fastfetch.jsonc",
            "wt-visual.json",
            "shaders/active.glsl",
            "shaders/active.hlsl",
        ] {
            assert!(output.artifacts.contains(path), "missing {path}");
        }
        let glsl = output.artifacts.get("shaders/active.glsl").unwrap();
        assert!(glsl.contains("KISEKI_QUALITY_LEVEL 2"));
        // Ghostty supplies its own preamble and `main()`.
        assert!(glsl.contains("mainImage"));
        assert!(!glsl.contains("#version"));
        assert!(!glsl.contains("void main()"));
        assert!(output
            .artifacts
            .get("shaders/active.hlsl")
            .unwrap()
            .contains("46.0000"));
        assert!(!output.diagnostics.has_fatal());
    }

    #[test]
    fn every_dynamic_profile_compiles_with_valid_shaders() {
        for profile in [
            RenderingProfile::Eco,
            RenderingProfile::Balanced,
            RenderingProfile::Ultra,
        ] {
            let output = compile_at(profile);
            assert!(
                output.artifacts.contains("shaders/active.glsl"),
                "{profile}"
            );
            assert!(
                output.artifacts.contains("shaders/active.hlsl"),
                "{profile}"
            );
            assert!(!output.diagnostics.has_fatal(), "{profile}");
            let level = profile.quality_level().to_string();
            assert!(output
                .artifacts
                .get("shaders/active.glsl")
                .unwrap()
                .contains(&format!("#define KISEKI_QUALITY_LEVEL {level}")));
        }
    }

    #[test]
    fn static_and_accessibility_profiles_emit_no_shader() {
        for profile in [RenderingProfile::Static, RenderingProfile::Accessibility] {
            let output = compile_at(profile);
            assert!(
                !output.artifacts.contains("shaders/active.glsl"),
                "{profile}"
            );
            assert!(
                !output.artifacts.contains("shaders/active.hlsl"),
                "{profile}"
            );
            let ghostty = output.artifacts.get("ghostty.conf").unwrap();
            assert!(ghostty.contains("custom-shader =\n"), "{ghostty}");
            assert!(
                ghostty.contains("custom-shader-animation = false\n"),
                "{ghostty}"
            );
            assert!(!ghostty.contains("active.glsl"), "{ghostty}");
            let payload =
                WtVisualPayload::from_json(output.artifacts.get("wt-visual.json").unwrap())
                    .unwrap();
            assert!(payload
                .defaults
                .keys()
                .all(|key| !key.starts_with("experimental")));
        }
    }

    #[test]
    fn accessibility_removes_wallpaper_and_transparency() {
        let output = compile_at(RenderingProfile::Accessibility);
        let ghostty = output.artifacts.get("ghostty.conf").unwrap();
        assert!(ghostty.contains("background-image =\n"), "{ghostty}");
        assert!(ghostty.contains("background-blur = false\n"), "{ghostty}");
        assert!(ghostty.contains("background-opacity = 1.0000"), "{ghostty}");
    }

    #[test]
    fn compilation_is_byte_for_byte_deterministic() {
        let first = compile_at(RenderingProfile::Ultra);
        let second = compile_at(RenderingProfile::Ultra);
        assert_eq!(first, second);
        assert_eq!(first.artifacts.paths(), second.artifacts.paths());

        let (theme, opts) = input(RenderingProfile::Ultra);
        let skipped = compile(
            &CompileInput::new(&theme, opts.with_skip_shader_validation(true))
                .with_glsl(Some(GLSL))
                .with_hlsl(Some(HLSL))
                .with_logo(Some(LOGO)),
        )
        .unwrap();
        assert_eq!(first.artifacts, skipped.artifacts);
    }

    #[test]
    fn fastfetch_logo_is_absolute() {
        let output = compile_at(RenderingProfile::Balanced);
        let raw = output.artifacts.get("fastfetch.jsonc").unwrap();
        let parsed = fastfetch::parse_body(raw).unwrap();
        let logo = parsed["logo"]["source"].as_str().unwrap();
        assert!(Path::new(logo).is_absolute(), "{logo}");
        assert!(
            logo.replace('\\', "/").ends_with("/assets/logo.txt"),
            "{logo}"
        );
        #[cfg(windows)]
        assert!(!logo.contains('/'), "mixed separators on Windows: {logo}");
        assert!(fastfetch::is_declarative(&parsed));
    }

    #[test]
    fn prompt_has_no_command_segments() {
        let output = compile_at(RenderingProfile::Balanced);
        let raw = output.artifacts.get("prompt.omp.json").unwrap();
        let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert!(prompt::omp_is_declarative(&parsed));
        assert!(!raw.contains("\"command\""));
    }

    #[test]
    fn prompt_policy_controls_artifacts() {
        let (theme, options) = input(RenderingProfile::Balanced);
        let output = compile(
            &CompileInput::new(&theme, options.with_prompt_policy(PromptPolicy::Disabled))
                .with_glsl(Some(GLSL))
                .with_hlsl(Some(HLSL)),
        )
        .unwrap();
        assert!(!output.artifacts.contains("prompt.omp.json"));
        assert!(!output.artifacts.contains("starship-palette.toml"));
        let zsh = output.artifacts.get("env.zsh").unwrap();
        assert!(!zsh.contains("POSH_THEME"));
        assert!(output
            .diagnostics
            .items
            .iter()
            .any(|diagnostic| diagnostic.code == "compiler.prompt.disabled"));
    }

    #[test]
    fn missing_shader_template_is_a_hard_error() {
        let theme = theme(RenderingProfile::Balanced);
        let error = compile(&CompileInput::new(&theme, options())).unwrap_err();
        assert!(error.to_string().contains("GLSL template"), "{error}");
    }

    #[test]
    fn invalid_shader_template_is_rejected_before_emitting() {
        let theme = theme(RenderingProfile::Balanced);
        let bad = "void mainImage(out vec4 c, in vec2 p) { c = vec4(smoothstep(0.9, 0.1, p.x)); }";
        let error = compile(
            &CompileInput::new(&theme, options())
                .with_glsl(Some(bad))
                .with_hlsl(Some(HLSL)),
        )
        .unwrap_err();
        assert!(error.to_string().contains("smoothstep"), "{error}");
    }

    #[test]
    fn shell_init_is_available_for_both_shells() {
        let zsh = shell_init_script(ShellKind::Zsh, Path::new("/home/zz/.config/kiseki"), false);
        assert!(zsh.contains("_kiseki_sync_hook"));
        let pwsh = shell_init_script(ShellKind::Pwsh, Path::new("/home/zz/.config/kiseki"), false);
        assert!(pwsh.contains("_KisekiSyncHook"));
    }

    #[test]
    fn donor_asset_roots_supply_wallpaper_shaders_and_logo() {
        // `kiseki compose --atmosphere` / `--overrides`: the resolved theme
        // declares the *donor's* paths, so the compile options must point at the
        // donor's directory rather than the active theme's.
        let (theme, options) = input(RenderingProfile::Balanced);
        #[cfg(windows)]
        let donor = PathBuf::from(r"C:\data\themes\shinkai-rain");
        #[cfg(not(windows))]
        let donor = PathBuf::from("/data/themes/shinkai-rain");
        let output = compile(
            &CompileInput::new(
                &theme,
                options
                    .with_atmosphere_dir(Some(donor.clone()))
                    .with_overrides_dir(Some(donor.clone())),
            )
            .with_glsl(Some(GLSL))
            .with_hlsl(Some(HLSL))
            .with_logo(Some(LOGO)),
        )
        .unwrap();
        let payload =
            WtVisualPayload::from_json(output.artifacts.get("wt-visual.json").unwrap()).unwrap();
        let wallpaper = payload.defaults["experimental.pixelShaderImagePath"]
            .as_str()
            .unwrap();
        assert!(
            wallpaper.starts_with(&donor.to_string_lossy().to_string()),
            "{wallpaper}"
        );
        // Live shader mode also carries native full-bleed `backgroundImage`
        // so the donor wallpaper fills Windows Terminal's outer padding area.
        assert_eq!(
            payload.defaults["backgroundImage"].as_str(),
            Some(wallpaper)
        );
        let ghostty = output.artifacts.get("ghostty.conf").unwrap();
        assert!(
            ghostty.contains(&donor.to_string_lossy().to_string()),
            "{ghostty}"
        );
        let fastfetch =
            fastfetch::parse_body(output.artifacts.get("fastfetch.jsonc").unwrap()).unwrap();
        let logo = fastfetch["logo"]["source"].as_str().unwrap();
        assert!(
            logo.starts_with(&donor.to_string_lossy().to_string()),
            "{logo}"
        );

        // Static profile (no shader) carries the donor wallpaper on `backgroundImage`.
        let (static_theme, static_options) = input(RenderingProfile::Static);
        let static_output = compile(
            &CompileInput::new(
                &static_theme,
                static_options.with_atmosphere_dir(Some(donor.clone())),
            )
            .with_logo(Some(LOGO)),
        )
        .unwrap();
        let static_payload =
            WtVisualPayload::from_json(static_output.artifacts.get("wt-visual.json").unwrap())
                .unwrap();
        let static_wall = static_payload.defaults["backgroundImage"].as_str().unwrap();
        assert!(
            static_wall.starts_with(&donor.to_string_lossy().to_string()),
            "{static_wall}"
        );

        // Without a donor the active theme root is used.
        let (theme, options) = input(RenderingProfile::Balanced);
        assert_eq!(options.atmosphere_root(), options.theme_root);
        assert_eq!(options.overrides_root(), options.theme_root);
        let _ = theme;
    }

    #[test]
    fn artifacts_never_contain_shell_integration_or_keybinds() {
        let output = compile_at(RenderingProfile::Balanced);
        for path in output.artifacts.paths() {
            let content = output.artifacts.get(path).unwrap();
            assert!(!content.contains("shell-integration"), "{path}");
            assert!(!content.contains("keybind"), "{path}");
        }
    }
}
