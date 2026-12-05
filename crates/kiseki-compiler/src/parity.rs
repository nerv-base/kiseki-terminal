//! Explicit cross-target semantic token coverage matrix.
//!
//! Each semantic token family declared in `tokens.v1.schema.json` has a known
//! contract per compilation target:
//! - [`TokenSupport::Exact`]: rendered directly in the same semantic model.
//! - [`TokenSupport::Adapted`]: rendered through a deterministic unit or model
//!   conversion (e.g. `1 - opacity`, macOS CoreText point scaling, `purple`
//!   aliasing `magenta`, layered `Color` + `File` compositing).
//! - [`TokenSupport::Degraded`]: the target lacks native support and degrades
//!   gracefully without error.
//! - [`TokenSupport::NotApplicable`]: the token does not belong to the target's
//!   domain (for example wallpaper on a shell environment script).
//!
//! Keeping this matrix in code gives `kiseki status` / `doctor` and CI a
//! single authoritative reference and prevents schema fields from silently
//! becoming unconsumed dead weight.

use serde::{Deserialize, Serialize};

/// How faithfully a target represents a semantic token family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenSupport {
    Exact,
    Adapted,
    Degraded,
    NotApplicable,
}

impl TokenSupport {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Adapted => "adapted",
            Self::Degraded => "degraded",
            Self::NotApplicable => "n/a",
        }
    }

    /// True when the target actively consumes this token family.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Exact | Self::Adapted)
    }
}

/// Every semantic token family in `ResolvedTheme`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SemanticTokenFamily {
    CanvasAndText,
    Ansi16,
    CursorAndSelection,
    UiChrome,
    Syntax19,
    DiffAndInline,
    WindowOpacity,
    WindowBlurAndRadius,
    WindowPadding,
    WindowMica,
    WallpaperAndOpacity,
    WallpaperFitAndAlign,
    DynamicShader,
    FontFamiliesAndSize,
    LineHeight,
    Ligatures,
    CursorShapeAndBlink,
    PromptPresetAndColors,
    FzfAndEza,
    FastfetchCard,
}

impl SemanticTokenFamily {
    pub const ALL: &'static [Self] = &[
        Self::CanvasAndText,
        Self::Ansi16,
        Self::CursorAndSelection,
        Self::UiChrome,
        Self::Syntax19,
        Self::DiffAndInline,
        Self::WindowOpacity,
        Self::WindowBlurAndRadius,
        Self::WindowPadding,
        Self::WindowMica,
        Self::WallpaperAndOpacity,
        Self::WallpaperFitAndAlign,
        Self::DynamicShader,
        Self::FontFamiliesAndSize,
        Self::LineHeight,
        Self::Ligatures,
        Self::CursorShapeAndBlink,
        Self::PromptPresetAndColors,
        Self::FzfAndEza,
        Self::FastfetchCard,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CanvasAndText => "palette.surfaces/text",
            Self::Ansi16 => "palette.ansi",
            Self::CursorAndSelection => "palette.interaction",
            Self::UiChrome => "ui",
            Self::Syntax19 => "syntax",
            Self::DiffAndInline => "diff",
            Self::WindowOpacity => "atmosphere.window.opacity",
            Self::WindowBlurAndRadius => "atmosphere.window.blur/blurRadius",
            Self::WindowPadding => "atmosphere.window.padding",
            Self::WindowMica => "atmosphere.window.useMica",
            Self::WallpaperAndOpacity => "atmosphere.wallpaper.path/opacity",
            Self::WallpaperFitAndAlign => "atmosphere.wallpaper.fit/alignment",
            Self::DynamicShader => "atmosphere.shader",
            Self::FontFamiliesAndSize => "typography.families/sizePt",
            Self::LineHeight => "typography.lineHeight",
            Self::Ligatures => "typography.ligatures",
            Self::CursorShapeAndBlink => "overrides.terminal.cursor",
            Self::PromptPresetAndColors => "overrides.prompt",
            Self::FzfAndEza => "overrides.fzf/eza",
            Self::FastfetchCard => "overrides.fastfetch",
        }
    }
}

/// One cell in the semantic coverage matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageEntry {
    pub target: &'static str,
    pub family: SemanticTokenFamily,
    pub support: TokenSupport,
    pub note: &'static str,
}

use SemanticTokenFamily as F;
use TokenSupport as S;

/// Authoritative coverage matrix for every compiled target.
pub const COVERAGE_MATRIX: &[CoverageEntry] = &[
    // --- Ghostty ---
    CoverageEntry { target: "ghostty", family: F::CanvasAndText, support: S::Exact, note: "background / foreground" },
    CoverageEntry { target: "ghostty", family: F::Ansi16, support: S::Exact, note: "palette = 0..15" },
    CoverageEntry { target: "ghostty", family: F::CursorAndSelection, support: S::Exact, note: "cursor-color / cursor-text / selection-*" },
    CoverageEntry { target: "ghostty", family: F::UiChrome, support: S::Degraded, note: "macos-titlebar-style only" },
    CoverageEntry { target: "ghostty", family: F::WindowOpacity, support: S::Exact, note: "background-opacity + unfocused-split-opacity" },
    CoverageEntry { target: "ghostty", family: F::WindowBlurAndRadius, support: S::Exact, note: "background-blur = <radius|true|false>" },
    CoverageEntry { target: "ghostty", family: F::WindowPadding, support: S::Exact, note: "window-padding-x/y" },
    CoverageEntry { target: "ghostty", family: F::WindowMica, support: S::NotApplicable, note: "Windows-only material" },
    CoverageEntry { target: "ghostty", family: F::WallpaperAndOpacity, support: S::Exact, note: "background-image / background-image-opacity (explicit clear when disabled)" },
    CoverageEntry { target: "ghostty", family: F::WallpaperFitAndAlign, support: S::Exact, note: "background-image-fit / background-image-position" },
    CoverageEntry { target: "ghostty", family: F::DynamicShader, support: S::Adapted, note: "GLSL single-pass iChannel0 postprocess + kiseki_bg_mask + automatic Metal/OpenGL Y-origin bridge" },
    CoverageEntry { target: "ghostty", family: F::FontFamiliesAndSize, support: S::Adapted, note: "fallback stack + configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "ghostty", family: F::LineHeight, support: S::Adapted, note: "adjust-cell-height = <delta>%" },
    CoverageEntry { target: "ghostty", family: F::Ligatures, support: S::Exact, note: "font-feature = liga / -liga" },
    CoverageEntry { target: "ghostty", family: F::CursorShapeAndBlink, support: S::Exact, note: "cursor-style / cursor-style-blink" },

    // --- Windows Terminal ---
    CoverageEntry { target: "windows-terminal", family: F::CanvasAndText, support: S::Exact, note: "schemes[].background / foreground" },
    CoverageEntry { target: "windows-terminal", family: F::Ansi16, support: S::Adapted, note: "magenta -> purple, brightMagenta -> brightPurple" },
    CoverageEntry { target: "windows-terminal", family: F::CursorAndSelection, support: S::Adapted, note: "cursorColor / selectionBackground (no cursorText/selectionFg)" },
    CoverageEntry { target: "windows-terminal", family: F::UiChrome, support: S::Exact, note: "themes[].tab / tabRow / window" },
    CoverageEntry { target: "windows-terminal", family: F::WindowOpacity, support: S::Adapted, note: "opacity / unfocusedAppearance.opacity as 0..100%" },
    CoverageEntry { target: "windows-terminal", family: F::WindowBlurAndRadius, support: S::Adapted, note: "useAcrylic boolean (Windows DWM controls radius)" },
    CoverageEntry { target: "windows-terminal", family: F::WindowPadding, support: S::Adapted, note: "padding as 'x, y, x, y'" },
    CoverageEntry { target: "windows-terminal", family: F::WindowMica, support: S::Exact, note: "top-level useMica" },
    CoverageEntry { target: "windows-terminal", family: F::WallpaperAndOpacity, support: S::Exact, note: "backgroundImage* + unfocusedAppearance.backgroundImageOpacity (static) or t1 shader image + KISEKI_BG_OPACITY" },
    CoverageEntry { target: "windows-terminal", family: F::WallpaperFitAndAlign, support: S::Adapted, note: "uniformToFill/uniform/fill + camelCase alignment" },
    CoverageEntry { target: "windows-terminal", family: F::DynamicShader, support: S::Adapted, note: "HLSL layered t0(text) + t1(wallpaper) Source-Over" },
    CoverageEntry { target: "windows-terminal", family: F::FontFamiliesAndSize, support: S::Exact, note: "comma-joined fallback face + 96 DPI baseline sizePt" },
    CoverageEntry { target: "windows-terminal", family: F::LineHeight, support: S::Adapted, note: "font.cellHeight multiplier string" },
    CoverageEntry { target: "windows-terminal", family: F::Ligatures, support: S::Degraded, note: "preserved under user font.features" },
    CoverageEntry { target: "windows-terminal", family: F::CursorShapeAndBlink, support: S::Adapted, note: "cursorShape vocabulary (no blink toggle)" },

    // --- Kitty ---
    CoverageEntry { target: "kitty", family: F::CanvasAndText, support: S::Exact, note: "background / foreground" },
    CoverageEntry { target: "kitty", family: F::Ansi16, support: S::Exact, note: "color0..color15" },
    CoverageEntry { target: "kitty", family: F::CursorAndSelection, support: S::Exact, note: "cursor / cursor_text_color / selection_*" },
    CoverageEntry { target: "kitty", family: F::UiChrome, support: S::Exact, note: "tab_bar_background / active|inactive_tab / border" },
    CoverageEntry { target: "kitty", family: F::WindowOpacity, support: S::Exact, note: "background_opacity" },
    CoverageEntry { target: "kitty", family: F::WindowBlurAndRadius, support: S::Exact, note: "background_blur <radius>" },
    CoverageEntry { target: "kitty", family: F::WindowPadding, support: S::Exact, note: "window_padding_width y x" },
    CoverageEntry { target: "kitty", family: F::WallpaperAndOpacity, support: S::Adapted, note: "background_tint = 1.0 - wallpaper_opacity" },
    CoverageEntry { target: "kitty", family: F::WallpaperFitAndAlign, support: S::Adapted, note: "cscaled / scaled (no alignment anchor)" },
    CoverageEntry { target: "kitty", family: F::DynamicShader, support: S::Degraded, note: "falls back to static wallpaper" },
    CoverageEntry { target: "kitty", family: F::FontFamiliesAndSize, support: S::Adapted, note: "primary family + configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "kitty", family: F::LineHeight, support: S::Adapted, note: "modify_font cell_height <pct>%" },
    CoverageEntry { target: "kitty", family: F::Ligatures, support: S::Exact, note: "disable_ligatures never / always" },
    CoverageEntry { target: "kitty", family: F::CursorShapeAndBlink, support: S::Adapted, note: "cursor_shape + cursor_blink_interval -1/0" },

    // --- WezTerm ---
    CoverageEntry { target: "wezterm", family: F::CanvasAndText, support: S::Exact, note: "config.colors.background / foreground" },
    CoverageEntry { target: "wezterm", family: F::Ansi16, support: S::Exact, note: "ansi[1..8] + brights[1..8]" },
    CoverageEntry { target: "wezterm", family: F::CursorAndSelection, support: S::Exact, note: "cursor_bg/fg/border + selection_bg/fg" },
    CoverageEntry { target: "wezterm", family: F::UiChrome, support: S::Exact, note: "tab_bar.background / active_tab / inactive_tab + split" },
    CoverageEntry { target: "wezterm", family: F::WindowOpacity, support: S::Exact, note: "window_background_opacity + Color layer opacity" },
    CoverageEntry { target: "wezterm", family: F::WindowBlurAndRadius, support: S::Adapted, note: "macOS blur radius; Windows 10/11 Acrylic on WezTerm 20230712+" },
    CoverageEntry { target: "wezterm", family: F::WindowMica, support: S::Adapted, note: "win32_system_backdrop = Mica on Windows 11 build 22621+ with translucent windows" },
    CoverageEntry { target: "wezterm", family: F::WindowPadding, support: S::Exact, note: "window_padding { left, right, top, bottom }" },
    CoverageEntry { target: "wezterm", family: F::WallpaperAndOpacity, support: S::Adapted, note: "layered config.background Color(base) + File(premultiplied window×wallpaper opacity)" },
    CoverageEntry { target: "wezterm", family: F::WallpaperFitAndAlign, support: S::Exact, note: "width/height Cover|Contain|100% + horizontal/vertical_align" },
    CoverageEntry { target: "wezterm", family: F::DynamicShader, support: S::Degraded, note: "falls back to static layered wallpaper" },
    CoverageEntry { target: "wezterm", family: F::FontFamiliesAndSize, support: S::Adapted, note: "font_with_fallback + configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "wezterm", family: F::LineHeight, support: S::Exact, note: "config.line_height" },
    CoverageEntry { target: "wezterm", family: F::Ligatures, support: S::Adapted, note: "harfbuzz_features disables liga when false" },
    CoverageEntry { target: "wezterm", family: F::CursorShapeAndBlink, support: S::Exact, note: "Steady*/Blinking* default_cursor_style" },

    // --- iTerm2 ---
    CoverageEntry { target: "iterm2", family: F::CanvasAndText, support: S::Adapted, note: "sRGB 0..1 component dicts" },
    CoverageEntry { target: "iterm2", family: F::Ansi16, support: S::Adapted, note: "Ansi 0..15 Color sRGB dicts" },
    CoverageEntry { target: "iterm2", family: F::CursorAndSelection, support: S::Adapted, note: "Cursor/Selection sRGB dicts" },
    CoverageEntry { target: "iterm2", family: F::WindowOpacity, support: S::Adapted, note: "Transparency = 1.0 - window_opacity" },
    CoverageEntry { target: "iterm2", family: F::WindowBlurAndRadius, support: S::Exact, note: "Blur + Blur Radius" },
    CoverageEntry { target: "iterm2", family: F::WallpaperAndOpacity, support: S::Adapted, note: "Background Image Location + Blend = 1.0 - opacity" },
    CoverageEntry { target: "iterm2", family: F::WallpaperFitAndAlign, support: S::Adapted, note: "Background Image Mode 0/2/3 (no alignment anchor)" },
    CoverageEntry { target: "iterm2", family: F::DynamicShader, support: S::Degraded, note: "falls back to static wallpaper" },
    CoverageEntry { target: "iterm2", family: F::FontFamiliesAndSize, support: S::Adapted, note: "Normal Font '<family> <size>' with configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "iterm2", family: F::LineHeight, support: S::Exact, note: "Vertical Spacing" },
    CoverageEntry { target: "iterm2", family: F::Ligatures, support: S::Exact, note: "ASCII Ligatures" },
    CoverageEntry { target: "iterm2", family: F::CursorShapeAndBlink, support: S::Adapted, note: "Cursor Type 0/1/2 + Blinking Cursor" },

    // --- Alacritty ---
    CoverageEntry { target: "alacritty", family: F::CanvasAndText, support: S::Exact, note: "[colors.primary]" },
    CoverageEntry { target: "alacritty", family: F::Ansi16, support: S::Exact, note: "[colors.normal] + [colors.bright]" },
    CoverageEntry { target: "alacritty", family: F::CursorAndSelection, support: S::Exact, note: "[colors.cursor] + [colors.selection]" },
    CoverageEntry { target: "alacritty", family: F::WindowOpacity, support: S::Exact, note: "[window] opacity" },
    CoverageEntry { target: "alacritty", family: F::WindowBlurAndRadius, support: S::Adapted, note: "[window] blur boolean" },
    CoverageEntry { target: "alacritty", family: F::WindowPadding, support: S::Exact, note: "[window] padding { x, y }" },
    CoverageEntry { target: "alacritty", family: F::WallpaperAndOpacity, support: S::Degraded, note: "Alacritty has no wallpaper support" },
    CoverageEntry { target: "alacritty", family: F::DynamicShader, support: S::Degraded, note: "Alacritty has no custom shader support" },
    CoverageEntry { target: "alacritty", family: F::FontFamiliesAndSize, support: S::Adapted, note: "[font.normal] primary family + configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "alacritty", family: F::LineHeight, support: S::Degraded, note: "pixel-only font.offset not synthesized from multiplier" },
    CoverageEntry { target: "alacritty", family: F::CursorShapeAndBlink, support: S::Exact, note: "[cursor.style] shape + blinking" },

    // --- Apple Terminal ---
    CoverageEntry { target: "apple-terminal", family: F::CanvasAndText, support: S::Exact, note: "sRGB NSColor archives in the default profile" },
    CoverageEntry { target: "apple-terminal", family: F::Ansi16, support: S::Exact, note: "eight ANSI and eight bright ANSI profile colors" },
    CoverageEntry { target: "apple-terminal", family: F::CursorAndSelection, support: S::Adapted, note: "cursor color only" },
    CoverageEntry { target: "apple-terminal", family: F::FontFamiliesAndSize, support: S::Adapted, note: "primary family + configurable macOS dpiScale (default 1.25x)" },
    CoverageEntry { target: "apple-terminal", family: F::WallpaperAndOpacity, support: S::Degraded, note: "palette + font only" },

    // --- Prompt / Shell / Fastfetch / Tier 2 ---
    CoverageEntry { target: "oh-my-posh", family: F::PromptPresetAndColors, support: S::Exact, note: "all 6 presets + segmentColors + labels" },
    CoverageEntry { target: "starship", family: F::PromptPresetAndColors, support: S::Exact, note: "all 6 presets + [palettes.kiseki] + labels" },
    CoverageEntry { target: "shells", family: F::Syntax19, support: S::Adapted, note: "zsh-syntax-highlighting / fish_color_* / PSReadLine" },
    CoverageEntry { target: "shells", family: F::FzfAndEza, support: S::Exact, note: "FZF_DEFAULT_OPTS + EZA_COLORS across zsh/bash/fish/pwsh" },
    CoverageEntry { target: "fastfetch", family: F::FastfetchCard, support: S::Exact, note: "TrueColor SGR card + logo + renamed labels" },
    CoverageEntry { target: "neovim", family: F::Syntax19, support: S::Exact, note: "Vim + Treesitter highlight groups" },
    CoverageEntry { target: "neovim", family: F::DiffAndInline, support: S::Exact, note: "DiffAdd / DiffDelete / DiffChange / DiffText" },
    CoverageEntry { target: "neovim", family: F::UiChrome, support: S::Exact, note: "StatusLine / TabLine* / FloatBorder / WinSeparator" },
    CoverageEntry { target: "helix", family: F::Syntax19, support: S::Exact, note: "Helix TOML scopes" },
    CoverageEntry { target: "bat", family: F::Syntax19, support: S::Exact, note: "TextMate .tmTheme XML scopes" },
    CoverageEntry { target: "delta", family: F::DiffAndInline, support: S::Exact, note: "plus/minus + inline emph backgrounds" },
    // --- Coding Agent TUIs (RFC-0007) ---
    CoverageEntry { target: "opencode", family: F::CanvasAndText, support: S::Exact, note: "theme.background / text / textMuted / backgroundPanel / backgroundElement" },
    CoverageEntry { target: "opencode", family: F::UiChrome, support: S::Exact, note: "theme.border / borderActive / borderSubtle / backgroundMenu / selectedListItemText" },
    CoverageEntry { target: "opencode", family: F::Syntax19, support: S::Adapted, note: "theme.syntax* (9 slots; several syntax families collapse)" },
    CoverageEntry { target: "opencode", family: F::DiffAndInline, support: S::Exact, note: "theme.diff* (12) + markdown* (14)" },
    CoverageEntry { target: "opencode", family: F::CursorAndSelection, support: S::Adapted, note: "selectedListItemText only (no cursor token)" },
    CoverageEntry { target: "opencode", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; host falls back to the terminal palette" },

    CoverageEntry { target: "claude-code", family: F::CanvasAndText, support: S::Adapted, note: "overrides.text / inverseText + base preset background" },
    CoverageEntry { target: "claude-code", family: F::Ansi16, support: S::Adapted, note: "dark-ansi / light-ansi base preset for transparent mode" },
    CoverageEntry { target: "claude-code", family: F::UiChrome, support: S::Adapted, note: "promptBorder / bashBorder / permission / composerSidebarBackground / userMessageBackground" },
    CoverageEntry { target: "claude-code", family: F::CursorAndSelection, support: S::Adapted, note: "overrides.selectionBg" },
    CoverageEntry { target: "claude-code", family: F::DiffAndInline, support: S::Adapted, note: "diffAdded / diffRemoved / *Dimmed / *Word" },
    CoverageEntry { target: "claude-code", family: F::Syntax19, support: S::Degraded, note: "no syntax tokens; host owns its highlighter" },

    CoverageEntry { target: "codex", family: F::CanvasAndText, support: S::Adapted, note: "global foreground only; background omitted by design (host never reads it)" },
    CoverageEntry { target: "codex", family: F::CursorAndSelection, support: S::Adapted, note: "caret / selection / selectionForeground / lineHighlight" },
    CoverageEntry { target: "codex", family: F::UiChrome, support: S::Adapted, note: "codex.accent + 10 status-* scopes" },
    CoverageEntry { target: "codex", family: F::Syntax19, support: S::Exact, note: "TextMate .tmTheme scopes (21 rules)" },
    CoverageEntry { target: "codex", family: F::DiffAndInline, support: S::Adapted, note: "markup.inserted / markup.deleted line backgrounds" },
    CoverageEntry { target: "codex", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots in .tmTheme" },

    CoverageEntry { target: "pi", family: F::CanvasAndText, support: S::Exact, note: "vars.base / text / textSecondary / muted / dim" },
    CoverageEntry { target: "pi", family: F::CursorAndSelection, support: S::Adapted, note: "selectedBg / searchMatchBg / searchMatchText" },
    CoverageEntry { target: "pi", family: F::UiChrome, support: S::Exact, note: "border / borderAccent / borderMuted / scrollbar* / bashMode" },
    CoverageEntry { target: "pi", family: F::Syntax19, support: S::Adapted, note: "colors.syntax* (9 slots)" },
    CoverageEntry { target: "pi", family: F::DiffAndInline, support: S::Exact, note: "toolDiff* + md* (incl. code block bg)" },
    CoverageEntry { target: "pi", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; `\"\"` = terminal default is the transparency mechanism" },

    CoverageEntry { target: "stepcode", family: F::CanvasAndText, support: S::Exact, note: "Pi-compatible vars (51) + colors (57)" },
    CoverageEntry { target: "stepcode", family: F::CursorAndSelection, support: S::Adapted, note: "selectedBg / searchMatchBg / searchMatchText" },
    CoverageEntry { target: "stepcode", family: F::UiChrome, support: S::Exact, note: "border* + scrollbarThumb + codeInlineBg + mdTableHeader" },
    CoverageEntry { target: "stepcode", family: F::Syntax19, support: S::Adapted, note: "colors.syntax* (9 slots)" },
    CoverageEntry { target: "stepcode", family: F::DiffAndInline, support: S::Exact, note: "toolDiff* + md*" },
    CoverageEntry { target: "stepcode", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; `\"\"` = terminal default" },

    CoverageEntry { target: "gemini-cli", family: F::CanvasAndText, support: S::Exact, note: "Background / Foreground (flat) or background.primary / text.primary (nested)" },
    CoverageEntry { target: "gemini-cli", family: F::UiChrome, support: S::Adapted, note: "DarkGray / Comment / GradientColors / FocusBackground / InputBackground / MessageBackground" },
    CoverageEntry { target: "gemini-cli", family: F::DiffAndInline, support: S::Adapted, note: "DiffAdded / DiffRemoved" },
    CoverageEntry { target: "gemini-cli", family: F::Syntax19, support: S::Degraded, note: "no syntax tokens in ui.customThemes" },
    CoverageEntry { target: "gemini-cli", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; `none` is not a legal colour (use ui.useBackgroundColor=false)" },
    CoverageEntry { target: "gemini-cli", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens" },

    CoverageEntry { target: "qwen-code", family: F::CanvasAndText, support: S::Exact, note: "ui.customThemes.Kiseki Background / Foreground" },
    CoverageEntry { target: "qwen-code", family: F::UiChrome, support: S::Adapted, note: "DarkGray / Comment / GradientColors" },
    CoverageEntry { target: "qwen-code", family: F::DiffAndInline, support: S::Adapted, note: "DiffAdded / DiffRemoved / DiffModified" },
    CoverageEntry { target: "qwen-code", family: F::Syntax19, support: S::Degraded, note: "no syntax tokens in ui.customThemes" },
    CoverageEntry { target: "qwen-code", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; built-in ANSI themes are separate" },
    CoverageEntry { target: "qwen-code", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens" },

    CoverageEntry { target: "qoder", family: F::CanvasAndText, support: S::Exact, note: "ui.customThemes.Kiseki flat Background/Foreground + nested text.primary/background.primary" },
    CoverageEntry { target: "qoder", family: F::UiChrome, support: S::Exact, note: "nested border.default / border.focused / ui.comment / ui.symbol / ui.gradient + status.*" },
    CoverageEntry { target: "qoder", family: F::DiffAndInline, support: S::Exact, note: "flat DiffAdded/DiffRemoved + nested background.diff.added/removed" },
    CoverageEntry { target: "qoder", family: F::Syntax19, support: S::Degraded, note: "no syntax tokens in ui.customThemes" },
    CoverageEntry { target: "qoder", family: F::Ansi16, support: S::Degraded, note: "ANSI themes are a separate built-in family" },
    CoverageEntry { target: "qoder", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens" },

    CoverageEntry { target: "crush", family: F::CanvasAndText, support: S::Exact, note: "bg_base / fg_base / fg_subtle / fg_more_subtle / fg_most_subtle" },
    CoverageEntry { target: "crush", family: F::Ansi16, support: S::Exact, note: "ansi_black..ansi_white + ansi_bright_* (16)" },
    CoverageEntry { target: "crush", family: F::UiChrome, support: S::Adapted, note: "separator / button / button_subtle / button_inactive / button_hovered / bg_*_visible" },
    CoverageEntry { target: "crush", family: F::DiffAndInline, support: S::Adapted, note: "diff_insert_*/diff_delete_* (fg + code_bg + gutter_bg); no diffContext" },
    CoverageEntry { target: "crush", family: F::Syntax19, support: S::Degraded, note: "only `keyword`; the 30 chroma keys are host-API only" },
    CoverageEntry { target: "crush", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens; transparency is options.tui.transparent" },

    CoverageEntry { target: "kimi", family: F::CanvasAndText, support: S::Adapted, note: "text / textStrong / textDim / textMuted (no background token at all)" },
    CoverageEntry { target: "kimi", family: F::UiChrome, support: S::Adapted, note: "border / borderFocus / roleUser / shellMode" },
    CoverageEntry { target: "kimi", family: F::DiffAndInline, support: S::Adapted, note: "diffAdded / diffRemoved / *Strong / diffGutter / diffMeta" },
    CoverageEntry { target: "kimi", family: F::Syntax19, support: S::Degraded, note: "syntax highlighting is not themeable" },
    CoverageEntry { target: "kimi", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; no `\"\"` form, so it is always see-through" },
    CoverageEntry { target: "kimi", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens" },

    CoverageEntry { target: "minimax-code", family: F::CanvasAndText, support: S::Adapted, note: "text / muted / dim / border / line (background inherits the terminal)" },
    CoverageEntry { target: "minimax-code", family: F::UiChrome, support: S::Adapted, note: "brand / wordmarkHighlight / wordmarkShadow / signal / orbit / accent" },
    CoverageEntry { target: "minimax-code", family: F::Syntax19, support: S::Adapted, note: "syntax.* (13 fixed hue names)" },
    CoverageEntry { target: "minimax-code", family: F::DiffAndInline, support: S::Adapted, note: "diffAddedBg / diffRemovedBg / markdown*" },
    CoverageEntry { target: "minimax-code", family: F::Ansi16, support: S::Degraded, note: "no ANSI slots; `\"\"` is falsy in 0.8.2 so transparency is impossible" },
    CoverageEntry { target: "minimax-code", family: F::CursorAndSelection, support: S::Degraded, note: "no cursor/selection tokens" },

    CoverageEntry { target: "agy", family: F::CanvasAndText, support: S::Adapted, note: "colorScheme: terminal — inherits the terminal background/foreground" },
    CoverageEntry { target: "agy", family: F::Ansi16, support: S::Exact, note: "16-colour terminal passthrough" },
    CoverageEntry { target: "agy", family: F::Syntax19, support: S::Degraded, note: "no custom theme support at all" },
    CoverageEntry { target: "agy", family: F::DiffAndInline, support: S::Degraded, note: "no custom theme support at all" },
    CoverageEntry { target: "agy", family: F::UiChrome, support: S::Degraded, note: "no custom theme support at all" },
    CoverageEntry { target: "agy", family: F::CursorAndSelection, support: S::Degraded, note: "no custom theme support at all" },

    CoverageEntry { target: "copilot", family: F::CanvasAndText, support: S::Adapted, note: "`/theme default` — inherits the terminal background/foreground" },
    CoverageEntry { target: "copilot", family: F::Ansi16, support: S::Adapted, note: "16-colour passthrough; non-`github` families derive from queried terminal colours" },
    CoverageEntry { target: "copilot", family: F::Syntax19, support: S::Degraded, note: "`theme` is a closed enum; no custom theme files" },
    CoverageEntry { target: "copilot", family: F::DiffAndInline, support: S::Degraded, note: "`theme` is a closed enum; no custom theme files" },
    CoverageEntry { target: "copilot", family: F::UiChrome, support: S::Degraded, note: "`theme` is a closed enum; no custom theme files" },
    CoverageEntry { target: "copilot", family: F::CursorAndSelection, support: S::Degraded, note: "`theme` is a closed enum; no custom theme files" },

    CoverageEntry { target: "tmux", family: F::UiChrome, support: S::Exact, note: "status/tab/border/selection styles" },
    CoverageEntry { target: "btop", family: F::UiChrome, support: S::Exact, note: "box/border/meter/gradient theme keys" },
];

/// Returns all coverage entries for a given semantic token family.
pub fn coverage_for_family(family: SemanticTokenFamily) -> Vec<&'static CoverageEntry> {
    COVERAGE_MATRIX
        .iter()
        .filter(|entry| entry.family == family)
        .collect()
}

/// Returns all coverage entries for a given target ID.
pub fn coverage_for_target(target: &str) -> Vec<&'static CoverageEntry> {
    COVERAGE_MATRIX
        .iter()
        .filter(|entry| entry.target == target)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_semantic_token_family_is_actively_consumed_by_at_least_one_target() {
        for &family in SemanticTokenFamily::ALL {
            let active = coverage_for_family(family)
                .into_iter()
                .filter(|entry| entry.support.is_active())
                .count();
            assert!(
                active > 0,
                "token family {} has no active compiler consumer",
                family.as_str()
            );
        }
    }

    #[test]
    fn no_duplicate_target_family_entries() {
        let mut seen = std::collections::BTreeSet::new();
        for entry in COVERAGE_MATRIX {
            assert!(
                seen.insert((entry.target, entry.family.as_str())),
                "duplicate coverage entry ({}, {})",
                entry.target,
                entry.family.as_str()
            );
        }
    }

    /// Every coding agent Kiseki ships an adapter for must appear in the
    /// coverage matrix, otherwise `status` / `doctor` silently under-report the
    /// agent side and the matrix stops being an authoritative reference.
    #[test]
    fn every_known_coding_agent_has_coverage() {
        for &agent in kiseki_types::policy::KNOWN_CODING_AGENTS {
            let entries = COVERAGE_MATRIX
                .iter()
                .filter(|entry| entry.target == agent)
                .count();
            assert!(
                entries > 0,
                "coding agent `{agent}` has no coverage matrix entry"
            );
        }
    }
}
