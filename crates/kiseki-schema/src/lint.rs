//! WCAG 2.1 contrast lint (RFC-0002 §4).
//!
//! Errors block installation; warnings are advisory. `Accessibility` profile
//! rendering repairs the errors instead of reporting them (see `resolve`).

use kiseki_types::{Color, Diagnostic, DiagnosticReport, DiagnosticSeverity};
use serde::{Deserialize, Serialize};

use crate::tokens::{AgentTokens, MarkdownTokens, PaletteTokens, SyntaxTokens};

/// Minimum ratios from the RFC-0002 table.
pub mod threshold {
    /// `text.primary` vs `surfaces.base` — WCAG AAA.
    pub const TEXT_PRIMARY: f64 = 7.0;
    /// `text.secondary` vs `surfaces.base` — WCAG AA.
    pub const TEXT_SECONDARY: f64 = 4.5;
    /// `text.muted` / `syntax.comment` vs `surfaces.base`.
    pub const TEXT_MUTED: f64 = 3.0;
    /// ANSI red/green/yellow/blue/magenta/cyan vs `surfaces.base`.
    pub const ANSI: f64 = 4.0;
    /// `selectionFg` vs `selectionBg`.
    pub const SELECTION: f64 = 4.5;
    /// `cursorText` vs `cursor`.
    pub const CURSOR: f64 = 4.5;
    /// Recommended ceiling above the muted floor.
    pub const TEXT_MUTED_RECOMMENDED: f64 = 3.8;
    /// Recommended ANSI ratio.
    pub const ANSI_RECOMMENDED: f64 = 4.5;
    /// Recommended selection ratio.
    pub const SELECTION_RECOMMENDED: f64 = 6.0;
}

/// One contrast measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastCheck {
    /// Stable identifier, e.g. `text.primary`.
    pub name: String,
    pub foreground: Color,
    pub background: Color,
    pub ratio: f64,
    /// Minimum ratio that must be met (error threshold).
    pub minimum: f64,
    /// Advisory ratio that is nice to meet.
    pub recommended: Option<f64>,
}

impl ContrastCheck {
    pub fn passes_minimum(&self) -> bool {
        self.ratio >= self.minimum
    }

    pub fn meets_recommended(&self) -> bool {
        self.recommended.is_none_or(|target| self.ratio >= target)
    }
}

/// The full contrast report for one palette.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ContrastReport {
    pub checks: Vec<ContrastCheck>,
}

impl ContrastReport {
    /// True when every check clears its error threshold.
    pub fn is_compliant(&self) -> bool {
        self.checks.iter().all(ContrastCheck::passes_minimum)
    }

    /// Converts the report into schema diagnostics.
    pub fn to_diagnostics(&self) -> DiagnosticReport {
        let mut report = DiagnosticReport::new();
        for check in &self.checks {
            if !check.passes_minimum() {
                report.push(Diagnostic::new(
                    DiagnosticSeverity::Error,
                    "wcag.contrast.fail",
                    format!(
                        "{} has {:.2}:1 contrast against its background (requires {:.1}:1)",
                        check.name, check.ratio, check.minimum
                    ),
                ));
            } else if !check.meets_recommended() {
                let target = check.recommended.unwrap_or_default();
                report.push(Diagnostic::new(
                    DiagnosticSeverity::Warning,
                    "wcag.contrast.recommended",
                    format!(
                        "{} has {:.2}:1 contrast, below the recommended {:.1}:1",
                        check.name, check.ratio, target
                    ),
                ));
            }
        }
        report
    }

    /// Looks up a single check by name.
    pub fn get(&self, name: &str) -> Option<&ContrastCheck> {
        self.checks.iter().find(|check| check.name == name)
    }
}

/// Measures every required contrast pair for a palette.
pub fn lint_contrast(palette: &PaletteTokens, syntax: Option<&SyntaxTokens>) -> ContrastReport {
    let base = palette.surfaces.base;
    let base_lum = base.relative_luminance();
    let mut checks = Vec::with_capacity(if syntax.is_some() { 12 } else { 11 });

    let mut push_against_base =
        |name: &str, foreground: Color, minimum: f64, recommended: Option<f64>| {
            checks.push(ContrastCheck {
                name: name.to_string(),
                foreground,
                background: base,
                ratio: foreground.contrast_ratio_with_luminance(base_lum),
                minimum,
                recommended,
            });
        };

    push_against_base(
        "text.primary",
        palette.text.primary,
        threshold::TEXT_PRIMARY,
        None,
    );
    push_against_base(
        "text.secondary",
        palette.text.secondary,
        threshold::TEXT_SECONDARY,
        None,
    );
    push_against_base(
        "text.muted",
        palette.text.muted,
        threshold::TEXT_MUTED,
        Some(threshold::TEXT_MUTED_RECOMMENDED),
    );
    if let Some(syntax) = syntax {
        push_against_base(
            "syntax.comment",
            syntax.comment,
            threshold::TEXT_MUTED,
            Some(threshold::TEXT_MUTED_RECOMMENDED),
        );
    }
    for (name, color) in [
        ("ansi.red", palette.ansi.red),
        ("ansi.green", palette.ansi.green),
        ("ansi.yellow", palette.ansi.yellow),
        ("ansi.blue", palette.ansi.blue),
        ("ansi.magenta", palette.ansi.magenta),
        ("ansi.cyan", palette.ansi.cyan),
    ] {
        push_against_base(
            name,
            color,
            threshold::ANSI,
            Some(threshold::ANSI_RECOMMENDED),
        );
    }
    checks.push(ContrastCheck {
        name: "interaction.selectionFg".to_string(),
        foreground: palette.interaction.selection_fg,
        background: palette.interaction.selection_bg,
        ratio: palette
            .interaction
            .selection_fg
            .contrast_ratio(palette.interaction.selection_bg),
        minimum: threshold::SELECTION,
        recommended: Some(threshold::SELECTION_RECOMMENDED),
    });
    checks.push(ContrastCheck {
        name: "interaction.cursorText".to_string(),
        foreground: palette.interaction.cursor_text,
        background: palette.interaction.cursor,
        ratio: palette
            .interaction
            .cursor_text
            .contrast_ratio(palette.interaction.cursor),
        minimum: threshold::CURSOR,
        recommended: None,
    });

    ContrastReport { checks }
}

/// Measures RFC-0007 §3.2 contrast pairs for coding agent TUI themes.
pub fn lint_agent_contrast(
    palette: &PaletteTokens,
    markdown: &MarkdownTokens,
    agent: &AgentTokens,
) -> ContrastReport {
    let base = palette.surfaces.base;
    let base_lum = base.relative_luminance();
    let mut checks = Vec::with_capacity(9);
    let mut push = |name: &str,
                    foreground: Color,
                    background: Color,
                    minimum: f64,
                    recommended: Option<f64>| {
        let ratio = if background == base {
            foreground.contrast_ratio_with_luminance(base_lum)
        } else {
            foreground.contrast_ratio(background)
        };
        checks.push(ContrastCheck {
            name: name.to_string(),
            foreground,
            background,
            ratio,
            minimum,
            recommended,
        });
    };

    push(
        "agent.thinkingFg",
        agent.thinking_fg,
        base,
        threshold::TEXT_MUTED,
        Some(threshold::TEXT_MUTED_RECOMMENDED),
    );
    push(
        "agent.userMessageFg",
        agent.user_message_fg,
        agent.user_message_bg,
        threshold::TEXT_SECONDARY,
        None,
    );
    push(
        "agent.assistantAccent",
        agent.assistant_accent,
        base,
        threshold::ANSI,
        Some(threshold::ANSI_RECOMMENDED),
    );
    push(
        "agent.permissionAccent",
        agent.permission_accent,
        base,
        threshold::ANSI,
        Some(threshold::ANSI_RECOMMENDED),
    );
    push(
        "agent.toolTitleFg",
        agent.tool_title_fg,
        agent.tool_pending_bg,
        threshold::TEXT_SECONDARY,
        None,
    );
    push(
        "markdown.heading",
        markdown.heading,
        base,
        threshold::TEXT_SECONDARY,
        None,
    );
    push(
        "markdown.code",
        markdown.code,
        markdown.code_block_bg,
        threshold::TEXT_SECONDARY,
        None,
    );
    push(
        "markdown.blockquote",
        markdown.blockquote,
        base,
        threshold::TEXT_MUTED,
        Some(threshold::TEXT_MUTED_RECOMMENDED),
    );
    push(
        "markdown.link",
        markdown.link,
        base,
        threshold::TEXT_SECONDARY,
        None,
    );

    ContrastReport { checks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::nerv_eva_tokens;

    #[test]
    fn nerv_eva_palette_is_compliant() {
        let tokens = nerv_eva_tokens();
        let report = lint_contrast(&tokens.palette, None);
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passes_minimum())
            .map(|check| format!("{} = {:.2}", check.name, check.ratio))
            .collect();
        assert!(report.is_compliant(), "failing: {failures:?}");
    }

    #[test]
    fn report_covers_every_required_pair() {
        let tokens = nerv_eva_tokens();
        let syntax = crate::derive::derive_syntax(&tokens.palette, None);
        let report = lint_contrast(&tokens.palette, Some(&syntax));
        for name in [
            "text.primary",
            "text.secondary",
            "text.muted",
            "syntax.comment",
            "ansi.red",
            "ansi.green",
            "ansi.yellow",
            "ansi.blue",
            "ansi.magenta",
            "ansi.cyan",
            "interaction.selectionFg",
            "interaction.cursorText",
        ] {
            assert!(report.get(name).is_some(), "missing check {name}");
        }
        assert_eq!(report.checks.len(), 12);
    }

    #[test]
    fn low_contrast_primary_text_is_fatal() {
        let mut tokens = nerv_eva_tokens();
        tokens.palette.text.primary = tokens
            .palette
            .surfaces
            .base
            .mix_oklch(kiseki_types::Color::WHITE, 0.2);
        let report = lint_contrast(&tokens.palette, None);
        assert!(!report.is_compliant());
        let diagnostics = report.to_diagnostics();
        assert!(diagnostics.has_fatal());
        assert!(diagnostics
            .iter()
            .any(|d| d.message.contains("text.primary")));
    }

    #[test]
    fn recommended_band_produces_warning_only() {
        let mut tokens = nerv_eva_tokens();
        // #666060 sits between 3.0 and 3.8 against the canvas.
        tokens.palette.text.muted = kiseki_types::Color::parse_hex("#666060").unwrap();
        let report = lint_contrast(&tokens.palette, None);
        let muted = report.get("text.muted").unwrap();
        assert!(muted.passes_minimum());
        assert!(!muted.meets_recommended());
        let diagnostics = report.to_diagnostics();
        assert!(!diagnostics.has_fatal());
        assert!(diagnostics
            .iter()
            .any(|d| d.code == "wcag.contrast.recommended"));
    }
}
