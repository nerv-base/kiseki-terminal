//! Deterministic L1 → L2 derivation (RFC-0002 §3.2).
//!
//! When a theme omits `syntax`, `diff` or `ui`, the compiler derives every slot
//! from L1 in OKLCH space. The same input always yields the same output, which
//! is what makes the compiler snapshot-testable.

use crate::tokens::{
    AgentTokenSurfaceMode, AgentTokens, DiffTokens, MarkdownTokens, PaletteTokens,
    PartialAgentTokens, PartialDiffTokens, PartialMarkdownTokens, PartialSyntaxTokens,
    PartialUiTokens, SyntaxTokens, UiTokens,
};

/// Minimum contrast a derived comment or thinking text must reach against the canvas.
const COMMENT_MIN_CONTRAST: f64 = 3.0;

/// Derives the complete syntax layer, preferring author-provided values.
pub fn derive_syntax(
    palette: &PaletteTokens,
    authored: Option<&PartialSyntaxTokens>,
) -> SyntaxTokens {
    let accent = palette.accents.primary;
    let accent2 = palette.accents.secondary;
    let tertiary = palette.accents.tertiary;
    let ansi = &palette.ansi;
    let text = &palette.text;
    let semantic = &palette.semantic;
    let base = palette.surfaces.base;

    SyntaxTokens {
        keyword: authored.and_then(|a| a.keyword).unwrap_or(accent2),
        operator: authored.and_then(|a| a.operator).unwrap_or(accent),
        function: authored.and_then(|a| a.function).unwrap_or(accent),
        method: authored
            .and_then(|a| a.method)
            .unwrap_or_else(|| accent.mix_oklch(text.primary, 0.25)),
        type_: authored.and_then(|a| a.r#type).unwrap_or(ansi.cyan),
        variable: authored.and_then(|a| a.variable).unwrap_or(text.primary),
        parameter: authored.and_then(|a| a.parameter).unwrap_or(ansi.yellow),
        property: authored.and_then(|a| a.property).unwrap_or(tertiary),
        string: authored.and_then(|a| a.string).unwrap_or(ansi.green),
        escape: authored.and_then(|a| a.escape).unwrap_or(ansi.bright_green),
        number: authored.and_then(|a| a.number).unwrap_or(ansi.yellow),
        boolean: authored.and_then(|a| a.boolean).unwrap_or(ansi.yellow),
        constant: authored
            .and_then(|a| a.constant)
            .unwrap_or(ansi.bright_magenta),
        // Comments must stay readable: clamp upward until they clear 3.0:1.
        comment: authored
            .and_then(|a| a.comment)
            .unwrap_or_else(|| text.muted.boost_contrast_to(base, COMMENT_MIN_CONTRAST)),
        punctuation: authored
            .and_then(|a| a.punctuation)
            .unwrap_or(palette.surfaces.overlay1),
        tag: authored.and_then(|a| a.tag).unwrap_or(accent2),
        attribute: authored.and_then(|a| a.attribute).unwrap_or(ansi.yellow),
        macro_: authored.and_then(|a| a.r#macro).unwrap_or(semantic.hint),
        invalid: authored.and_then(|a| a.invalid).unwrap_or(semantic.error),
    }
}

/// Derives the complete diff layer, preferring author-provided values.
pub fn derive_diff(palette: &PaletteTokens, authored: Option<&PartialDiffTokens>) -> DiffTokens {
    let base = palette.surfaces.base;
    let semantic = &palette.semantic;

    DiffTokens {
        add_fg: authored.and_then(|a| a.add_fg).unwrap_or(semantic.success),
        add_bg: authored
            .and_then(|a| a.add_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.success, 0.16)),
        delete_fg: authored.and_then(|a| a.delete_fg).unwrap_or(semantic.error),
        delete_bg: authored
            .and_then(|a| a.delete_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.error, 0.16)),
        change_fg: authored
            .and_then(|a| a.change_fg)
            .unwrap_or(semantic.warning),
        change_bg: authored
            .and_then(|a| a.change_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.warning, 0.16)),
        inline_add_bg: authored
            .and_then(|a| a.inline_add_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.success, 0.28)),
        inline_delete_bg: authored
            .and_then(|a| a.inline_delete_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.error, 0.28)),
        context_fg: authored
            .and_then(|a| a.context_fg)
            .unwrap_or(palette.text.secondary),
        hunk_header_fg: authored
            .and_then(|a| a.hunk_header_fg)
            .unwrap_or(semantic.info),
    }
}

/// Derives Markdown rendering tokens (RFC-0007 §3.2), preferring authored values.
pub fn derive_markdown(
    palette: &PaletteTokens,
    syntax: &SyntaxTokens,
    ui: &UiTokens,
    authored: Option<&PartialMarkdownTokens>,
) -> MarkdownTokens {
    let base = palette.surfaces.base;

    MarkdownTokens {
        text: authored
            .and_then(|a| a.text)
            .unwrap_or(palette.text.primary),
        heading: authored
            .and_then(|a| a.heading)
            .unwrap_or(palette.accents.primary),
        code: authored.and_then(|a| a.code).unwrap_or(syntax.string),
        code_block_bg: authored
            .and_then(|a| a.code_block_bg)
            .unwrap_or(palette.surfaces.mantle),
        blockquote: authored.and_then(|a| a.blockquote).unwrap_or_else(|| {
            palette
                .text
                .muted
                .boost_contrast_to(base, COMMENT_MIN_CONTRAST)
        }),
        link: authored
            .and_then(|a| a.link)
            .unwrap_or(palette.semantic.info),
        strong: authored
            .and_then(|a| a.strong)
            .unwrap_or(palette.text.primary),
        emph: authored
            .and_then(|a| a.emph)
            .unwrap_or(palette.accents.tertiary),
        hr: authored.and_then(|a| a.hr).unwrap_or(ui.border),
    }
}

/// Derives cross-agent TUI semantic tokens (RFC-0007 §3.2), preferring authored values.
pub fn derive_agent(
    palette: &PaletteTokens,
    ui: &UiTokens,
    has_atmosphere_bg: bool,
    authored: Option<&PartialAgentTokens>,
) -> AgentTokens {
    let base = palette.surfaces.base;
    let semantic = &palette.semantic;
    let default_surface = if has_atmosphere_bg {
        AgentTokenSurfaceMode::Transparent
    } else {
        AgentTokenSurfaceMode::Solid
    };

    AgentTokens {
        surface_mode: authored
            .and_then(|a| a.surface_mode)
            .unwrap_or(default_surface),
        assistant_accent: authored
            .and_then(|a| a.assistant_accent)
            .unwrap_or(palette.accents.primary),
        user_message_bg: authored
            .and_then(|a| a.user_message_bg)
            .unwrap_or(palette.surfaces.surface0),
        user_message_fg: authored
            .and_then(|a| a.user_message_fg)
            .unwrap_or(palette.text.primary),
        thinking_fg: authored.and_then(|a| a.thinking_fg).unwrap_or_else(|| {
            palette
                .text
                .muted
                .boost_contrast_to(base, COMMENT_MIN_CONTRAST)
        }),
        permission_accent: authored
            .and_then(|a| a.permission_accent)
            .unwrap_or(semantic.warning),
        prompt_border: authored
            .and_then(|a| a.prompt_border)
            .unwrap_or(ui.border_focused),
        shell_border: authored
            .and_then(|a| a.shell_border)
            .unwrap_or(palette.accents.secondary),
        tool_pending_bg: authored
            .and_then(|a| a.tool_pending_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.info, 0.14)),
        tool_success_bg: authored
            .and_then(|a| a.tool_success_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.success, 0.12)),
        tool_error_bg: authored
            .and_then(|a| a.tool_error_bg)
            .unwrap_or_else(|| base.mix_oklch(semantic.error, 0.14)),
        tool_title_fg: authored
            .and_then(|a| a.tool_title_fg)
            .unwrap_or(semantic.info),
    }
}

/// Derives the complete window-chrome layer, preferring author-provided values.
pub fn derive_ui(palette: &PaletteTokens, authored: Option<&PartialUiTokens>) -> UiTokens {
    let surfaces = &palette.surfaces;
    let text = &palette.text;

    let tab_bar_unfocused_bg = authored
        .and_then(|a| a.tab_bar_unfocused_bg)
        .unwrap_or_else(|| {
            let crust_oklch = surfaces.crust.to_oklch();
            let is_light = surfaces.base.to_oklch().l >= 0.5;
            let next_l = if is_light {
                // Light palettes would turn muddy grey under a 0.8x multiplier; step
                // gently downward on the lightness axis to stay perceptually light.
                (crust_oklch.l - 0.04).clamp(0.0, 1.0)
            } else {
                (crust_oklch.l * 0.8).clamp(0.0, 1.0)
            };
            kiseki_types::Oklch {
                l: next_l,
                ..crust_oklch
            }
            .to_color()
        });

    UiTokens {
        window_frame: authored
            .and_then(|a| a.window_frame)
            .unwrap_or(surfaces.surface2),
        window_frame_unfocused: authored
            .and_then(|a| a.window_frame_unfocused)
            .unwrap_or_else(|| surfaces.surface2.mix_oklch(surfaces.base, 0.5)),
        tab_bar_bg: authored
            .and_then(|a| a.tab_bar_bg)
            .unwrap_or(surfaces.crust),
        tab_bar_unfocused_bg,
        tab_active_bg: authored
            .and_then(|a| a.tab_active_bg)
            .unwrap_or(surfaces.surface0),
        tab_active_fg: authored
            .and_then(|a| a.tab_active_fg)
            .unwrap_or(text.primary),
        tab_inactive_bg: authored
            .and_then(|a| a.tab_inactive_bg)
            .unwrap_or(surfaces.mantle),
        tab_inactive_fg: authored
            .and_then(|a| a.tab_inactive_fg)
            .unwrap_or(surfaces.overlay0),
        statusline_bg: authored
            .and_then(|a| a.statusline_bg)
            .unwrap_or(surfaces.surface0),
        statusline_fg: authored
            .and_then(|a| a.statusline_fg)
            .unwrap_or(text.primary),
        border: authored.and_then(|a| a.border).unwrap_or(surfaces.surface2),
        border_focused: authored
            .and_then(|a| a.border_focused)
            .unwrap_or(palette.accents.primary),
        panel_bg: authored
            .and_then(|a| a.panel_bg)
            .unwrap_or_else(|| surfaces.base.mix_oklch(surfaces.mantle, 0.5)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::nerv_eva_tokens;

    #[test]
    fn derivation_matches_rfc_rules() {
        let tokens = nerv_eva_tokens();
        let palette = &tokens.palette;
        // Derive with no authored L2 so the RFC rules themselves are exercised.
        let syntax = derive_syntax(palette, None);

        assert_eq!(syntax.keyword, palette.accents.secondary);
        assert_eq!(syntax.function, palette.accents.primary);
        assert_eq!(syntax.string, palette.ansi.green);
        assert_eq!(syntax.number, palette.ansi.yellow);
        assert_eq!(syntax.boolean, palette.ansi.yellow);
        assert_eq!(syntax.type_, palette.ansi.cyan);
        assert_eq!(syntax.tag, palette.accents.secondary);
        assert_eq!(syntax.invalid, palette.semantic.error);
    }

    #[test]
    fn derived_comment_clears_readability_floor() {
        let tokens = nerv_eva_tokens();
        let syntax = derive_syntax(&tokens.palette, None);
        let ratio = syntax.comment.contrast_ratio(tokens.palette.surfaces.base);
        assert!(ratio >= COMMENT_MIN_CONTRAST, "comment contrast {ratio}");
    }

    #[test]
    fn derivation_is_deterministic() {
        let tokens = nerv_eva_tokens();
        let first = derive_syntax(&tokens.palette, None);
        let second = derive_syntax(&tokens.palette, None);
        assert_eq!(first, second);
    }

    #[test]
    fn authored_values_win_over_derivation() {
        let tokens = nerv_eva_tokens();
        let authored = tokens.syntax.as_ref().unwrap();
        let derived = derive_syntax(&tokens.palette, Some(authored));
        assert_eq!(derived.keyword, authored.keyword.unwrap());
        assert_eq!(derived.comment, authored.comment.unwrap());
    }

    #[test]
    fn diff_backgrounds_are_oklch_blends_of_the_canvas() {
        let tokens = nerv_eva_tokens();
        let diff = derive_diff(&tokens.palette, None);
        let base = tokens.palette.surfaces.base;
        let success_lum = tokens.palette.semantic.success.relative_luminance();
        let add_lum = diff.add_bg.relative_luminance();
        assert!(add_lum > base.relative_luminance());
        assert!(add_lum < success_lum);
        assert_eq!(
            diff.add_bg,
            base.mix_oklch(tokens.palette.semantic.success, 0.16)
        );
    }

    #[test]
    fn ui_chrome_follows_surface_ramp() {
        let tokens = nerv_eva_tokens();
        let ui = derive_ui(&tokens.palette, None);
        assert_eq!(ui.tab_bar_bg, tokens.palette.surfaces.crust);
        assert_eq!(ui.tab_active_bg, tokens.palette.surfaces.surface0);
        assert_eq!(ui.tab_inactive_bg, tokens.palette.surfaces.mantle);
        assert_eq!(ui.border_focused, tokens.palette.accents.primary);
        assert!(ui.tab_bar_unfocused_bg.relative_luminance() < ui.tab_bar_bg.relative_luminance());
    }
}
