//! Strongly typed theme model (RFC-0002).
//!
//! `manifest.json` describes package identity and provenance; `tokens.json`
//! holds the five composable token layers. Both deserialize straight into the
//! types in this module, and every optional field is genuinely optional so a
//! community theme can ship only L1.

use std::collections::BTreeMap;

use kiseki_types::{
    AgentSurfaceMode, Appearance, Color, Lang, LocalizedText, RenderingProfile, ThemeCategory,
    ThemeId,
};
use serde::{Deserialize, Serialize};

/// Current schema version understood by this build.
pub const SCHEMA_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

/// Declares which of the token layers a theme actually authors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayerKind {
    Palette,
    Syntax,
    Ui,
    Markdown,
    Agent,
    Atmosphere,
    Typography,
    Overrides,
}

impl LayerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Palette => "palette",
            Self::Syntax => "syntax",
            Self::Ui => "ui",
            Self::Markdown => "markdown",
            Self::Agent => "agent",
            Self::Atmosphere => "atmosphere",
            Self::Typography => "typography",
            Self::Overrides => "overrides",
        }
    }
}

/// Optional per-category preview image paths (RFC-0007 §2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestPreviews {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

fn is_default_category(category: &ThemeCategory) -> bool {
    *category == ThemeCategory::Terminal
}

/// Where a theme's artwork and shader code came from, for Gallery auditing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WallpaperOrigin {
    Original,
    Cc0,
    CcBy,
    Licensed,
    None,
}

/// Provenance of the shader templates bundled in a theme pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShaderOrigin {
    Original,
    MitAdapted,
    None,
}

/// Asset origin declarations (RFC-0004 §5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Provenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper_origin: Option<WallpaperOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_origin: Option<ShaderOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_repo: Option<String>,
}

/// A theme author entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// `manifest.json` — package identity, appearance and provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemeManifest {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema_ref: Option<String>,
    pub schema_version: u32,
    pub id: ThemeId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_i18n: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_i18n: Option<LocalizedText>,
    pub version: String,
    pub appearance: Appearance,
    #[serde(default, skip_serializing_if = "is_default_category")]
    pub category: ThemeCategory,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tuned_for: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_theme: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub authors: Vec<Author>,
    pub license: String,
    pub credits_file: String,
    pub layers: Vec<LayerKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_engine_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previews: Option<ManifestPreviews>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
}

impl ThemeManifest {
    /// True when the manifest declares the given layer.
    pub fn has_layer(&self, layer: LayerKind) -> bool {
        self.layers.contains(&layer)
    }

    /// Resolves the localized display name for `lang`, falling back to `name`.
    pub fn name_for(&self, lang: Lang) -> &str {
        self.name_i18n
            .as_ref()
            .and_then(|i18n| i18n.resolve(lang, Some(self.name.as_str())))
            .unwrap_or(self.name.as_str())
    }

    /// Resolves the localized subtitle for `lang`, falling back to `subtitle`.
    pub fn subtitle_for(&self, lang: Lang) -> Option<&str> {
        self.subtitle_i18n
            .as_ref()
            .and_then(|i18n| i18n.resolve(lang, self.subtitle.as_deref()))
            .or_else(|| self.subtitle.as_deref().filter(|s| !s.trim().is_empty()))
    }
}

// ---------------------------------------------------------------------------
// L1 palette
// ---------------------------------------------------------------------------

/// Background elevation ramp, darkest (`crust`) to most elevated (`surface2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SurfaceTokens {
    pub crust: Color,
    pub mantle: Color,
    pub base: Color,
    pub surface0: Color,
    pub surface1: Color,
    pub surface2: Color,
    pub overlay0: Color,
    pub overlay1: Color,
}

/// Text hierarchy tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextTokens {
    pub primary: Color,
    pub secondary: Color,
    pub muted: Color,
    pub inverse: Color,
}

/// The theme's identity colors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccentTokens {
    pub primary: Color,
    pub secondary: Color,
    pub tertiary: Color,
}

/// Semantic state colors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticTokens {
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    pub info: Color,
    pub hint: Color,
}

/// Cursor and selection tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InteractionTokens {
    pub cursor: Color,
    pub cursor_text: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub match_bg: Color,
    pub match_fg: Color,
}

/// Standard 16-color ANSI palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnsiTokens {
    pub black: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub white: Color,
    pub bright_black: Color,
    pub bright_red: Color,
    pub bright_green: Color,
    pub bright_yellow: Color,
    pub bright_blue: Color,
    pub bright_magenta: Color,
    pub bright_cyan: Color,
    pub bright_white: Color,
}

impl AnsiTokens {
    /// The 16 palette entries in ANSI index order (`0..=15`).
    pub fn as_indexed(&self) -> [Color; 16] {
        [
            self.black,
            self.red,
            self.green,
            self.yellow,
            self.blue,
            self.magenta,
            self.cyan,
            self.white,
            self.bright_black,
            self.bright_red,
            self.bright_green,
            self.bright_yellow,
            self.bright_blue,
            self.bright_magenta,
            self.bright_cyan,
            self.bright_white,
        ]
    }

    /// Named colors that must clear the WCAG contrast floor (RFC-0002 §4).
    pub fn contrast_checked(&self) -> [(&'static str, Color); 6] {
        [
            ("red", self.red),
            ("green", self.green),
            ("yellow", self.yellow),
            ("blue", self.blue),
            ("magenta", self.magenta),
            ("cyan", self.cyan),
        ]
    }
}

/// L1 — the only mandatory layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaletteTokens {
    pub surfaces: SurfaceTokens,
    pub text: TextTokens,
    pub accents: AccentTokens,
    pub semantic: SemanticTokens,
    pub interaction: InteractionTokens,
    pub ansi: AnsiTokens,
}

// ---------------------------------------------------------------------------
// L2 syntax / diff / ui
// ---------------------------------------------------------------------------

/// The 19 semantic syntax slots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyntaxTokens {
    pub keyword: Color,
    pub operator: Color,
    pub function: Color,
    pub method: Color,
    #[serde(rename = "type")]
    pub type_: Color,
    pub variable: Color,
    pub parameter: Color,
    pub property: Color,
    pub string: Color,
    pub escape: Color,
    pub number: Color,
    pub boolean: Color,
    pub constant: Color,
    pub comment: Color,
    pub punctuation: Color,
    pub tag: Color,
    pub attribute: Color,
    pub macro_: Color,
    pub invalid: Color,
}

/// Diff highlight tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiffTokens {
    pub add_fg: Color,
    pub add_bg: Color,
    pub delete_fg: Color,
    pub delete_bg: Color,
    pub change_fg: Color,
    pub change_bg: Color,
    pub inline_add_bg: Color,
    pub inline_delete_bg: Color,
    pub context_fg: Color,
    pub hunk_header_fg: Color,
}

/// Markdown rendering tokens for coding agent TUIs (RFC-0007 §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MarkdownTokens {
    pub text: Color,
    pub heading: Color,
    pub code: Color,
    pub code_block_bg: Color,
    pub blockquote: Color,
    pub link: Color,
    pub strong: Color,
    pub emph: Color,
    pub hr: Color,
}

/// Theme-declared default canvas mode for coding agent TUIs (RFC-0007 §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentTokenSurfaceMode {
    #[default]
    Solid,
    Transparent,
}

impl AgentTokenSurfaceMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Transparent => "transparent",
        }
    }

    pub const fn is_transparent(self) -> bool {
        matches!(self, Self::Transparent)
    }

    /// Resolves a user-level [`AgentSurfaceMode`] override against this theme default.
    pub const fn resolve(self, override_mode: AgentSurfaceMode) -> Self {
        match override_mode {
            AgentSurfaceMode::Auto => self,
            AgentSurfaceMode::Transparent => Self::Transparent,
            AgentSurfaceMode::Solid => Self::Solid,
        }
    }
}

/// Cross-agent semantic tokens (RFC-0007 §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentTokens {
    pub surface_mode: AgentTokenSurfaceMode,
    pub assistant_accent: Color,
    pub user_message_bg: Color,
    pub user_message_fg: Color,
    pub thinking_fg: Color,
    pub permission_accent: Color,
    pub prompt_border: Color,
    pub shell_border: Color,
    pub tool_pending_bg: Color,
    pub tool_success_bg: Color,
    pub tool_error_bg: Color,
    pub tool_title_fg: Color,
}

/// Window chrome tokens (tabs, frames, statusline, panels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiTokens {
    pub window_frame: Color,
    pub window_frame_unfocused: Color,
    pub tab_bar_bg: Color,
    pub tab_bar_unfocused_bg: Color,
    pub tab_active_bg: Color,
    pub tab_active_fg: Color,
    pub tab_inactive_bg: Color,
    pub tab_inactive_fg: Color,
    pub statusline_bg: Color,
    pub statusline_fg: Color,
    pub border: Color,
    pub border_focused: Color,
    pub panel_bg: Color,
}

// ---------------------------------------------------------------------------
// L3 atmosphere
// ---------------------------------------------------------------------------

/// Window transparency, blur and padding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowAtmosphere {
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfocused_opacity: Option<f64>,
    #[serde(default)]
    pub blur: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blur_radius: Option<u8>,
    #[serde(default)]
    pub use_mica: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Padding>,
}

fn default_opacity() -> f64 {
    1.0
}

/// Horizontal/vertical terminal padding in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Padding {
    pub x: u8,
    pub y: u8,
}

/// Which side of the canvas stays readable for code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SafeZoneSide {
    Left,
    Right,
    Center,
    None,
}

impl SafeZoneSide {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::None => "none",
        }
    }
}

/// Declared text-safe region of the wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeSafeZone {
    pub side: SafeZoneSide,
    pub start_x: f64,
    pub end_x: f64,
}

/// Where the wallpaper sits on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WallpaperAlignment {
    Center,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl WallpaperAlignment {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

/// How the wallpaper is scaled into the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperFit {
    Cover,
    Contain,
    Fill,
}

impl WallpaperFit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::Fill => "fill",
        }
    }
}

/// Alternative wallpaper assets for portrait/compact windows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WallpaperVariants {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
}

/// Wallpaper declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WallpaperAtmosphere {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfocused_opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<WallpaperAlignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<WallpaperFit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_safe_zone: Option<CodeSafeZone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<WallpaperVariants>,
}

/// A theme-declared shader parameter value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShaderParamValue {
    Number(f64),
    Bool(bool),
    Color(Color),
}

impl ShaderParamValue {
    /// Renders the value as a GLSL (`vec3`) or HLSL (`float3`) literal.
    pub fn to_shader_literal(&self, vec3_ctor: &str) -> String {
        match self {
            Self::Number(value) => format!("{value:.4}"),
            Self::Bool(value) => u8::from(*value).to_string(),
            Self::Color(color) => {
                let (r, g, b) = color.to_unit_rgb();
                format!("{vec3_ctor}({r:.6}, {g:.6}, {b:.6})")
            }
        }
    }

    /// Renders the value as a GLSL literal (`vec3(...)` for colors).
    pub fn to_glsl_literal(&self) -> String {
        self.to_shader_literal("vec3")
    }
}

/// Parameterized shader declaration (RFC-0004 §1).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShaderAtmosphere {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glsl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hlsl: Option<String>,
    /// Dynamic profiles implemented by this theme's shaders (`eco` / `balanced` / `ultra`).
    ///
    /// Engine-managed built-ins (`static`, `accessibility`) are always available
    /// without being listed here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<RenderingProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<RenderingProfile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ShaderParamValue>,
}

impl ShaderAtmosphere {
    /// True when at least one shader template (GLSL or HLSL) is declared.
    pub fn has_shader(&self) -> bool {
        self.glsl.is_some() || self.hlsl.is_some()
    }

    /// Canonical sorted list of dynamic shader profiles supported by this shader.
    ///
    /// Legacy packs that ship a shader template without an explicit `profiles`
    /// array default to `[eco, balanced]` (plus `ultra` if `defaultProfile` is
    /// `ultra`).
    pub fn declared_profiles(&self) -> Vec<RenderingProfile> {
        if !self.has_shader() {
            return Vec::new();
        }
        let mut out: Vec<RenderingProfile> = if !self.profiles.is_empty() {
            self.profiles
                .iter()
                .copied()
                .filter(|profile| profile.is_dynamic())
                .collect()
        } else {
            let mut defaults = vec![RenderingProfile::Eco, RenderingProfile::Balanced];
            if self.default_profile == Some(RenderingProfile::Ultra) {
                defaults.push(RenderingProfile::Ultra);
            }
            defaults
        };
        out.sort();
        out.dedup();
        out
    }

    /// Default rendering profile for this shader.
    pub fn effective_default_profile(&self) -> RenderingProfile {
        if !self.has_shader() {
            return RenderingProfile::Static;
        }
        let declared = self.declared_profiles();
        if let Some(profile) = self.default_profile {
            if !profile.is_dynamic() || declared.contains(&profile) {
                return profile;
            }
        }
        if declared.contains(&RenderingProfile::Balanced) {
            RenderingProfile::Balanced
        } else {
            declared.last().copied().unwrap_or(RenderingProfile::Static)
        }
    }

    /// Resolves a requested dynamic profile against the theme's declared tiers.
    ///
    /// Exact matches win; otherwise the highest declared tier below `requested`
    /// is chosen (for example `ultra -> balanced`), falling back to the theme's
    /// default dynamic tier or its lowest declared tier.
    pub fn resolve_dynamic_profile(&self, requested: RenderingProfile) -> Option<RenderingProfile> {
        let declared = self.declared_profiles();
        if declared.is_empty() {
            return None;
        }
        if declared.contains(&requested) {
            return Some(requested);
        }
        if let Some(&lower) = declared.iter().rev().find(|&&tier| tier < requested) {
            return Some(lower);
        }
        if let Some(default) = self.default_profile {
            if default.is_dynamic() && declared.contains(&default) {
                return Some(default);
            }
        }
        declared.first().copied()
    }
}

/// L3 — immersive atmosphere layer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowAtmosphere>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<WallpaperAtmosphere>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<ShaderAtmosphere>,
}

// ---------------------------------------------------------------------------
// L4 typography
// ---------------------------------------------------------------------------

/// Declared typography character of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TypographyStyle {
    #[serde(rename = "8bit")]
    EightBit,
    Code,
    Maple,
    Modern,
    Custom,
}

impl TypographyStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EightBit => "8bit",
            Self::Code => "code",
            Self::Maple => "maple",
            Self::Modern => "modern",
            Self::Custom => "custom",
        }
    }
}

/// Font weight keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontWeight {
    Thin,
    Light,
    Normal,
    Medium,
    Semibold,
    Bold,
}

impl FontWeight {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Thin => "thin",
            Self::Light => "light",
            Self::Normal => "normal",
            Self::Medium => "medium",
            Self::Semibold => "semibold",
            Self::Bold => "bold",
        }
    }

    /// CSS/OpenType numeric weight.
    pub const fn numeric(self) -> u16 {
        match self {
            Self::Thin => 100,
            Self::Light => 300,
            Self::Normal => 400,
            Self::Medium => 500,
            Self::Semibold => 600,
            Self::Bold => 700,
        }
    }
}

/// L4 — semantic font stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypographyTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<TypographyStyle>,
    pub families: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_pt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<FontWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ligatures: Option<bool>,
}

// ---------------------------------------------------------------------------
// L5 safe overrides
// ---------------------------------------------------------------------------

/// Cursor shape a terminal should render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorShape {
    Block,
    BlockHollow,
    Bar,
    Underline,
}

impl CursorShape {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::BlockHollow => "block-hollow",
            Self::Bar => "bar",
            Self::Underline => "underline",
        }
    }

    /// Windows Terminal's `cursorShape` vocabulary.
    pub const fn windows_terminal(self) -> &'static str {
        match self {
            Self::Block => "filledBox",
            Self::BlockHollow => "emptyBox",
            Self::Bar => "bar",
            Self::Underline => "underscore",
        }
    }
}

/// macOS titlebar treatment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MacosTitlebarStyle {
    Transparent,
    Tabs,
    Native,
}

impl MacosTitlebarStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transparent => "transparent",
            Self::Tabs => "tabs",
            Self::Native => "native",
        }
    }
}

/// Terminal visual overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_shape: Option<CursorShape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_blink: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_titlebar_style: Option<MacosTitlebarStyle>,
}

/// Built-in safe prompt skeleton names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PromptPreset {
    TacticalBar,
    PixelFrame,
    CinematicLine,
    ShrineRibbon,
    BubblePill,
    Minimal,
}

impl PromptPreset {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TacticalBar => "tactical-bar",
            Self::PixelFrame => "pixel-frame",
            Self::CinematicLine => "cinematic-line",
            Self::ShrineRibbon => "shrine-ribbon",
            Self::BubblePill => "bubble-pill",
            Self::Minimal => "minimal",
        }
    }
}

/// Prompt segment color overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptSegmentColors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge_fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_fg: Option<Color>,
}

/// Declarative prompt decoration. Deliberately has no field that could carry
/// an executable `command` segment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<PromptPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console_title_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment_colors: Option<PromptSegmentColors>,
}

/// fzf border style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FzfBorder {
    Sharp,
    Rounded,
    Bold,
    Double,
    None,
}

impl FzfBorder {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
            Self::Rounded => "rounded",
            Self::Bold => "bold",
            Self::Double => "double",
            Self::None => "none",
        }
    }
}

/// fzf glyph overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FzfOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<FzfBorder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

/// Static fastfetch field label renames.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FastfetchFieldLabels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime: Option<String>,
}

/// fastfetch presentation overrides (no `command` modules, ever).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FastfetchOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_labels: Option<FastfetchFieldLabels>,
}

/// Claude Code built-in base theme name (`~/.claude/themes/*.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClaudeCodeBase {
    Dark,
    Light,
    DarkAnsi,
    LightAnsi,
    DarkDaltonized,
    LightDaltonized,
}

impl ClaudeCodeBase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::DarkAnsi => "dark-ansi",
            Self::LightAnsi => "light-ansi",
            Self::DarkDaltonized => "dark-daltonized",
            Self::LightDaltonized => "light-daltonized",
        }
    }
}

/// L5 declarative overrides for Claude Code (RFC-0007 §3.3).
///
/// Only tokens that exist in Claude Code's own base presets are exposed.
/// The host drops any override key that is missing from the selected preset
/// (`Object.hasOwn` guard), so an unknown key would silently do nothing —
/// which is exactly why `thinking` and `secondaryText` are absent here even
/// though earlier Kiseki builds emitted them.
///
/// Undocumented host tokens (`autoAcceptShimmer`, `skill`, `background`,
/// `professionalBlue`, `chromeYellow`, `clawd_body`, `clawd_background`, the
/// two `*_FOR_SYSTEM_SPINNER` keys), the 14 `rainbow_*` keys and the 8
/// `*_FOR_SUBAGENTS_ONLY` keys are deliberately not modelled; authors who need
/// them use [`OverrideTokens::passthrough`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaudeCodeOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ClaudeCodeBase>,
    // Brand and text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse_text: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inactive: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember: Option<Color>,
    // Status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<Color>,
    // Input box and mode indicators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_mode: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_accept: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bash_border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ide: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_ultra: Option<Color>,
    // Diff rendering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added_dimmed: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed_dimmed: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added_word: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed_word: Option<Color>,
    // Fullscreen and panel backgrounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_background: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_background_hover: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bash_message_background_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_background_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer_sidebar_background: Option<Color>,
    // Usage meter (the host spells these two in snake_case).
    #[serde(rename = "rate_limit_fill")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_fill: Option<Color>,
    #[serde(rename = "rate_limit_empty")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_empty: Option<Color>,
    // Speaker labels in the brief layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_label_you: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_label_claude: Option<Color>,
    // Shimmer variants of the animated accents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_shimmer: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning_shimmer: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_shimmer: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_border_shimmer: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inactive_shimmer: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_mode_shimmer: Option<Color>,
}

/// L5 declarative overrides for OpenCode (RFC-0007 §3.3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenCodeOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added_line_number_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed_line_number_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_menu: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_subtle: Option<Color>,
    /// `selectedListItemText`. When absent, OpenCode derives it from
    /// `background`, and for a fully transparent background it instead picks
    /// black or white from the luminance of `primary` — which is rarely what
    /// an author wants, hence the explicit key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_list_item_text: Option<Color>,
    /// `thinkingOpacity` — a numeric knob (0.0–1.0, default 0.6) that no
    /// semantic layer can express.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_opacity: Option<f64>,
}

/// L5 declarative overrides for Pi Coding Agent (RFC-0007 §3.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_message_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_message_label: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_border: Option<Color>,
}

/// L5 declarative overrides for OpenAI Codex CLI (RFC-0007 §3.3).
///
/// Codex consumes a TextMate `.tmTheme`, so these map onto Codex's own UI
/// scopes rather than onto syntax scopes. Every scope named here was verified
/// present in the shipped `codex` binary (0.173.0): `codex.accent` is the only
/// `codex.*` scope that exists — `codex.secondary`, `codex.info`,
/// `codex.success`, `codex.warning` and `codex.danger` are absent from the
/// binary and are therefore not modelled. Likewise `settings.line_highlight`
/// is never read, so `inline_code_bg` is emitted as the background of the two
/// inline-code markdown scopes instead.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// OpenAI Codex CLI theme overrides.
///
/// Codex resolves its markdown table header from `entity.name.type` →
/// `support.type` → `variable` and its Mermaid nodes from the same three
/// scopes, and Mermaid edges from `comment`. Those are exactly the scopes the
/// syntax highlighter uses, so a table-header or Mermaid override could not be
/// told apart from the syntax colours — the keys are deliberately absent.
///
/// Only `codex.accent` is a Codex-specific scope (v0.173.0); the diff row
/// backgrounds, inline-code background and markdown scopes are shared with the
/// generic TextMate grammar.
pub struct CodexOverrides {
    /// `codex.accent` — the brand accent of the TUI chrome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Color>,
    // Diff row backgrounds (`markup.inserted` / `markup.deleted`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_inserted_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_deleted_bg: Option<Color>,
    /// Background of `markup.inline.raw.string.markdown` and
    /// `markup.raw.inline.markdown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_code_bg: Option<Color>,
    // Markdown rendering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_heading: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_emphasis: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_strong: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_list_marker: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_link: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_blockquote: Option<Color>,
}

/// L5 declarative overrides for Google Gemini CLI (RFC-0007 §3.3).
///
/// Only leaves that the host actually reads from a custom theme are modelled;
/// the brand/status/diff leaves come from L2. Verified against the shipped
/// 0.39.1 bundle: `background.message`, `background.input` and
/// `background.focus` are *never* read from the nested tree (they are always
/// recomputed from `Background` plus an opacity constant), and `ui.dark` is
/// likewise derived from the flat `DarkGray`, so none of those four are
/// exposed. `border_default` is honoured only through the flat `DarkGray`
/// key, which is what the compiler emits for it.
///
/// Gemini has no transparency token at all — a see-through canvas is the
/// `ui.useBackgroundColor` setting, handled by the adapter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeminiOverrides {
    /// `text.response` (falls back to `text.primary`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_response: Option<Color>,
    /// Emitted as the flat `DarkGray` key — the only form 0.39.1 reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_default: Option<Color>,
    /// `ui.symbol` (falls back to `Gray`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_symbol: Option<Color>,
    /// `ui.active` (falls back to `AccentBlue`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_active: Option<Color>,
    /// `ui.focus`, which seeds `FocusColor` and therefore `FocusBackground`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_focus: Option<Color>,
    /// `ui.gradient` / legacy `GradientColors`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Vec<Color>>,
}

/// L5 declarative overrides for Charm Crush (RFC-0007 §3.3).
///
/// Crush themes are a flat 56-key palette plus an inheritance `base`. The
/// keys modelled here are the ones with no semantic-layer equivalent; the
/// remaining palette keys are derived. Transparency is the global
/// `options.tui.transparent` setting, never a palette value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrushOverrides {
    /// Built-in or user theme name to inherit from (empty = `charmtone-panther`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_primary: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attention: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_more_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_most_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_more_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_most_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yolo: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_more_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_inactive: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_hovered: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_most_visible: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_less_visible: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_least_visible: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg_more_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg_most_subtle: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_insert_code_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_insert_gutter_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_delete_code_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_delete_gutter_bg: Option<Color>,
}

/// L5 declarative overrides for Kimi Code (RFC-0007 §3.3).
///
/// Kimi exposes exactly 19 TUI tokens and nothing else; every one of them is
/// modelled so an author can pin any of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KimiOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_strong: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_dim: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_muted: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_focus: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added_strong: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed_strong: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_gutter: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_meta: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_user: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_mode: Option<Color>,
}

/// L5 declarative overrides for MiniMax Code (RFC-0007 §3.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MinimaxCodeOverrides {
    /// Free-text `description` shown in the `/theme` panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    // Brand and wordmark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wordmark_highlight: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wordmark_shadow: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orbit: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Color>,
    // Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_heading: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_code: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_link: Option<Color>,
    // Surfaces and diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed_bg: Option<Color>,
    // Text and chrome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Color>,
    // Status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Color>,
    // The 13 fixed syntax hues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_blue: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_flamingo: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_green: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_mauve: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_overlay2: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_peach: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_pink: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_red: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_sapphire: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_subtext0: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_teal: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_text: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_yellow: Option<Color>,
}

/// L5 declarative overrides for StepCode (RFC-0007 §3.3).
///
/// StepCode derives from Pi and shares its token names, so `overrides.pi` is
/// applied first and these keys win on top. The two keys here are the ones
/// StepCode adds on top of Pi's set. `md_table_header` is accepted by the
/// shipped schema but has no renderer in 0.1.9, so setting it is currently
/// inert; it is kept so a theme keeps working once StepCode grows one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StepCodeOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_inline_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md_table_header: Option<Color>,
}

/// L5 declarative overrides for Qwen Code (RFC-0007 §3.3).
///
/// Qwen accepts both the legacy flat keys and a nested semantic tree; the
/// compiler emits both so either loader path resolves the same colors. The key
/// set below is the one the shipped 0.29.3 bundle actually reads: Qwen has no
/// `text.response`, no `background.message`/`input`/`focus` and no
/// `ui.active`/`dark`/`focus`, and `DiffModified` is documented but not
/// implemented — so none of those are modelled. Qwen *does* read the nested
/// `border.default`/`border.focused` (Gemini 0.39.1 does not) and the nested
/// `text.code`, and it adds dimmed warning/error leaves of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QwenCodeOverrides {
    // Flat legacy keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_blue: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_blue: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_purple: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_cyan: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_green: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_yellow: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_red: Option<Color>,
    /// `AccentYellowDim` / `status.warningDim`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_yellow_dim: Option<Color>,
    /// `AccentRedDim` / `status.errorDim`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_red_dim: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gray: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed: Option<Color>,
    // Nested-only leaves.
    /// `text.code` — Qwen's own extension of the Gemini tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_code: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_default: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_focused: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_symbol: Option<Color>,
    /// `GradientColors` / `ui.gradient`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Vec<Color>>,
}

/// L5 declarative overrides for Qoder CLI (RFC-0007 §3.3).
///
/// Qoder's `CustomTheme` accepts the flat Gemini-shaped keys *and* a nested
/// semantic tree; both are emitted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QoderOverrides {
    // Flat keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_blue: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_blue: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_purple: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_cyan: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_green: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_yellow: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_red: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gray: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_gray: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed: Option<Color>,
    // Nested semantic leaves with no flat equivalent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_secondary: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_link: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_accent: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_default: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_focused: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_symbol: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_error: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_success: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_warning: Option<Color>,
    /// `GradientColors` / `ui.gradient`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Vec<Color>>,
}

/// L5 — strictly declarative, zero-code-execution overrides.
///
/// `Eq` is intentionally not derived: [`OverrideTokens::passthrough`] holds
/// arbitrary JSON, which may contain floats.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverrideTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<PromptOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fzf: Option<FzfOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fastfetch: Option<FastfetchOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_code: Option<ClaudeCodeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencode: Option<OpenCodeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pi: Option<PiOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini: Option<GeminiOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crush: Option<CrushOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kimi: Option<KimiOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimax_code: Option<MinimaxCodeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepcode: Option<StepCodeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qwen_code: Option<QwenCodeOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qoder: Option<QoderOverrides>,
    /// Escape hatch: raw per-agent documents merged into the compiled artifact
    /// after the typed overrides.
    ///
    /// Keys are coding-agent ids (`claude-code`, `opencode`, `codex`, `pi`,
    /// `gemini-cli`, `crush`, `kimi`, `minimax-code`, `stepcode`, `qwen-code`,
    /// `qoder`, `agy`). Values are agent-specific: a JSON object merged into a JSON
    /// artifact, or for Codex a scope map `{ "<scope>": { "foreground":
    /// "#rrggbb", "background": "#rrggbb", "fontStyle": "bold" } }` plus an
    /// optional `settings` object. See `validate_overrides` for the limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passthrough: Option<BTreeMap<String, serde_json::Value>>,
}

// ---------------------------------------------------------------------------
// tokens.json root
// ---------------------------------------------------------------------------

/// `tokens.json` — the five composable token layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemeTokens {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema_ref: Option<String>,
    pub schema_version: u32,
    pub palette: PaletteTokens,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax: Option<PartialSyntaxTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<PartialDiffTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<PartialUiTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<PartialMarkdownTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<PartialAgentTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atmosphere: Option<AtmosphereTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typography: Option<TypographyTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<OverrideTokens>,
}

/// A theme pack as loaded from disk: manifest plus tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemePack {
    pub manifest: ThemeManifest,
    pub tokens: ThemeTokens,
}

impl ThemePack {
    /// Dynamic shader profiles declared by this pack (empty when it ships no shader).
    pub fn declared_shader_profiles(&self) -> Vec<RenderingProfile> {
        self.tokens
            .atmosphere
            .as_ref()
            .and_then(|atmosphere| atmosphere.shader.as_ref())
            .map(ShaderAtmosphere::declared_profiles)
            .unwrap_or_default()
    }

    /// All rendering profiles supported by this pack: engine built-ins (`static`,
    /// `accessibility`) plus every declared dynamic shader tier.
    pub fn available_profiles(&self) -> Vec<RenderingProfile> {
        let dynamic = self.declared_shader_profiles();
        let mut out = Vec::with_capacity(dynamic.len() + 2);
        out.push(RenderingProfile::Static);
        out.extend(dynamic);
        out.push(RenderingProfile::Accessibility);
        out
    }

    /// Default rendering profile for this pack (`static` when no shader ships).
    pub fn default_rendering_profile(&self) -> RenderingProfile {
        self.tokens
            .atmosphere
            .as_ref()
            .and_then(|atmosphere| atmosphere.shader.as_ref())
            .filter(|shader| shader.has_shader())
            .map(ShaderAtmosphere::effective_default_profile)
            .unwrap_or(RenderingProfile::Static)
    }
}

// ---------------------------------------------------------------------------
// Partial L2 shapes (authoring-time optionality)
// ---------------------------------------------------------------------------

macro_rules! partial_color_struct {
    (
        $(#[$meta:meta])*
        pub struct $name:ident { $( $field:ident ),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $name {
            $(
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub $field: Option<Color>,
            )*
        }
    };
}

partial_color_struct! {
    /// Authoring-time syntax layer; omitted slots derive from L1.
    pub struct PartialSyntaxTokens {
        keyword, operator, function, method, r#type, variable, parameter, property,
        string, escape, number, boolean, constant, comment, punctuation, tag,
        attribute, r#macro, invalid
    }
}

partial_color_struct! {
    /// Authoring-time diff layer; omitted slots derive from L1.
    pub struct PartialDiffTokens {
        add_fg, add_bg, delete_fg, delete_bg, change_fg, change_bg,
        inline_add_bg, inline_delete_bg, context_fg, hunk_header_fg
    }
}

partial_color_struct! {
    /// Authoring-time chrome layer; omitted slots derive from L1.
    pub struct PartialUiTokens {
        window_frame, window_frame_unfocused, tab_bar_bg, tab_bar_unfocused_bg,
        tab_active_bg, tab_active_fg, tab_inactive_bg, tab_inactive_fg,
        statusline_bg, statusline_fg, border, border_focused, panel_bg
    }
}

partial_color_struct! {
    /// Authoring-time Markdown layer (RFC-0007 §3.1); omitted slots derive from L1/L2.
    pub struct PartialMarkdownTokens {
        text, heading, code, code_block_bg, blockquote, link, strong, emph, hr
    }
}

/// Authoring-time cross-agent semantic layer (RFC-0007 §3.1); omitted slots derive from L1/L2.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PartialAgentTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_mode: Option<AgentTokenSurfaceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_accent: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_fg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_accent: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_border: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_pending_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_success_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_error_bg: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_title_fg: Option<Color>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_TOKENS: &str = r##"{
      "schemaVersion": 1,
      "palette": {
        "surfaces": {
          "crust": "#070506", "mantle": "#0E0B0C", "base": "#0B090A",
          "surface0": "#171214", "surface1": "#241418", "surface2": "#55383B",
          "overlay0": "#6F6462", "overlay1": "#A59A93"
        },
        "text": { "primary": "#ECE4DA", "secondary": "#DDD3C9", "muted": "#8C7D78", "inverse": "#0B090A" },
        "accents": { "primary": "#F06A22", "secondary": "#D8262E", "tertiary": "#62C6F2" },
        "semantic": { "error": "#F0413C", "warning": "#F5C96A", "success": "#3FE08A", "info": "#62C6F2", "hint": "#FF8A3D" },
        "interaction": {
          "cursor": "#F06A22", "cursorText": "#0B090A", "selectionBg": "#4E1218",
          "selectionFg": "#FFF7F2", "matchBg": "#4A2410", "matchFg": "#FFC08F"
        },
        "ansi": {
          "black": "#171214", "red": "#D8262E", "green": "#3FE08A", "yellow": "#F06A22",
          "blue": "#62C6F2", "magenta": "#E05A6D", "cyan": "#FF8A3D", "white": "#DDD3C9",
          "brightBlack": "#7D706B", "brightRed": "#F0413C", "brightGreen": "#86F7BB",
          "brightYellow": "#F5C96A", "brightBlue": "#8FD8FA", "brightMagenta": "#FFA58F",
          "brightCyan": "#FFC08F", "brightWhite": "#FFF7F2"
        }
      }
    }"##;

    #[test]
    fn minimal_l1_only_tokens_parse() {
        let tokens: ThemeTokens = serde_json::from_str(MINIMAL_TOKENS).unwrap();
        assert_eq!(
            tokens.palette.surfaces.base,
            Color::parse_hex("#0B090A").unwrap()
        );
        assert!(tokens.syntax.is_none());
        assert!(tokens.atmosphere.is_none());
        assert!(tokens.overrides.is_none());
    }

    #[test]
    fn ansi_index_order_matches_terminal_convention() {
        let tokens: ThemeTokens = serde_json::from_str(MINIMAL_TOKENS).unwrap();
        let indexed = tokens.palette.ansi.as_indexed();
        assert_eq!(indexed[0], tokens.palette.ansi.black);
        assert_eq!(indexed[1], tokens.palette.ansi.red);
        assert_eq!(indexed[15], tokens.palette.ansi.bright_white);
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let json = MINIMAL_TOKENS.replace(
            "\"schemaVersion\": 1,",
            "\"schemaVersion\": 1, \"evil\": 1,",
        );
        assert!(serde_json::from_str::<ThemeTokens>(&json).is_err());
    }

    #[test]
    fn shader_params_are_typed() {
        let json = r##"{
          "schemaVersion": 1,
          "palette": { "surfaces": { "crust": "#000000", "mantle": "#000000", "base": "#000000",
            "surface0": "#000000", "surface1": "#000000", "surface2": "#000000",
            "overlay0": "#000000", "overlay1": "#000000" },
            "text": { "primary": "#FFFFFF", "secondary": "#FFFFFF", "muted": "#808080", "inverse": "#000000" },
            "accents": { "primary": "#FF0000", "secondary": "#00FF00", "tertiary": "#0000FF" },
            "semantic": { "error": "#FF0000", "warning": "#FFFF00", "success": "#00FF00", "info": "#0000FF", "hint": "#FF00FF" },
            "interaction": { "cursor": "#FFFFFF", "cursorText": "#000000", "selectionBg": "#000080",
              "selectionFg": "#FFFFFF", "matchBg": "#404000", "matchFg": "#FFFF00" },
            "ansi": { "black": "#000000", "red": "#FF0000", "green": "#00FF00", "yellow": "#FFFF00",
              "blue": "#0000FF", "magenta": "#FF00FF", "cyan": "#00FFFF", "white": "#FFFFFF",
              "brightBlack": "#808080", "brightRed": "#FF8080", "brightGreen": "#80FF80",
              "brightYellow": "#FFFF80", "brightBlue": "#8080FF", "brightMagenta": "#FF80FF",
              "brightCyan": "#80FFFF", "brightWhite": "#FFFFFF" }
          },
          "atmosphere": { "shader": { "params": { "scanPeriodSec": 7.5, "glitch": true, "tint": "#F06A22" } } }
        }"##;
        let tokens: ThemeTokens = serde_json::from_str(json).unwrap();
        let params = &tokens.atmosphere.unwrap().shader.unwrap().params;
        assert!(matches!(
            params["scanPeriodSec"],
            ShaderParamValue::Number(_)
        ));
        assert!(matches!(params["glitch"], ShaderParamValue::Bool(true)));
        assert!(matches!(params["tint"], ShaderParamValue::Color(_)));
        assert_eq!(params["scanPeriodSec"].to_glsl_literal(), "7.5000");
        assert_eq!(params["glitch"].to_glsl_literal(), "1");
    }

    #[test]
    fn cursor_shape_maps_to_windows_terminal_vocabulary() {
        assert_eq!(CursorShape::Block.windows_terminal(), "filledBox");
        assert_eq!(CursorShape::BlockHollow.windows_terminal(), "emptyBox");
        assert_eq!(CursorShape::Underline.windows_terminal(), "underscore");
    }

    #[test]
    fn manifest_roundtrips() {
        let json = r##"{
          "schemaVersion": 1,
          "id": "nerv-eva",
          "name": "NERV UNIT-02",
          "version": "2.0.0",
          "appearance": "dark",
          "authors": [{ "name": "nerv-base", "url": "https://github.com/nerv-base" }],
          "license": "MIT",
          "creditsFile": "CREDITS.md",
          "layers": ["palette", "syntax", "ui"],
          "provenance": { "wallpaperOrigin": "original", "shaderOrigin": "original" }
        }"##;
        let manifest: ThemeManifest = serde_json::from_str(json).unwrap();
        assert_eq!(manifest.id.as_str(), "nerv-eva");
        assert!(manifest.has_layer(LayerKind::Palette));
        assert!(!manifest.has_layer(LayerKind::Atmosphere));
        assert_eq!(
            manifest.provenance.unwrap().wallpaper_origin,
            Some(WallpaperOrigin::Original)
        );
    }
}
