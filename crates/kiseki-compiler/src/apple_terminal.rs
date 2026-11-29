//! Data-only visual settings for macOS Terminal. The transaction engine encodes
//! the colors and font with AppKit when updating the user's default profile.

use kiseki_schema::ResolvedTheme;
use kiseki_types::{Color, Diagnostic, KisekiError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisualSettings {
    pub background: Color,
    pub text: Color,
    pub bold_text: Color,
    pub cursor: Color,
    pub ansi: [Color; 16],
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
}

pub fn render(
    theme: &ResolvedTheme,
    font_families: &[String],
    macos_font_scale: impl Into<crate::MacOsFontScale>,
) -> Result<String> {
    let palette = &theme.palette;
    let visual = VisualSettings {
        background: palette.surfaces.base,
        text: palette.text.primary,
        bold_text: palette.accents.primary,
        cursor: palette.interaction.cursor,
        ansi: palette.ansi.as_indexed(),
        font_family: font_families.first().cloned(),
        font_size: theme
            .typography
            .size_pt
            .map(|size| macos_font_scale.into().points(size)),
    };
    serde_json::to_string_pretty(&visual).map_err(|e| KisekiError::compiler(e.to_string()))
}

pub fn lint(content: &str) -> Vec<Diagnostic> {
    match serde_json::from_str::<VisualSettings>(content) {
        Ok(_) => Vec::new(),
        Err(e) => vec![Diagnostic::error(
            "adapter.apple-terminal.visual",
            format!("Invalid Apple Terminal visual settings / Apple Terminal 视觉配置无效：{e}"),
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_behavior_keys_and_incomplete_palettes() {
        let mut visual = serde_json::json!({
            "background":"#000000", "text":"#ffffff", "boldText":"#ffffff", "cursor":"#ffffff",
            "ansi":vec!["#010203";16]
        });
        assert!(lint(&visual.to_string()).is_empty());
        visual["CommandString"] = "ssh build".into();
        assert!(lint(&visual.to_string())[0].is_fatal());
        visual.as_object_mut().unwrap().remove("CommandString");
        visual["ansi"].as_array_mut().unwrap().pop();
        assert!(lint(&visual.to_string())[0].is_fatal());
    }
}
