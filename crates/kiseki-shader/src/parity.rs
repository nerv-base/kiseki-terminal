//! Cross-platform GLSL / HLSL shader parity checks.
//!
//! Ghostty (`live.glsl`, single-pass postprocess over `iChannel0`) and Windows
//! Terminal (`live.hlsl`, layered `t0` + `t1` compositing) necessarily differ
//! in how they sample textures, so themes author two templates. This module
//! guards against semantic drift between them by checking that declared theme
//! parameters, quality tiers, accent colors and narrow-pane handling stay in
//! sync across both templates.

use std::collections::BTreeSet;

use kiseki_schema::ResolvedTheme;
use kiseki_types::Diagnostic;

use crate::header::to_macro_case;

/// Core cross-platform symbols that should appear in both templates whenever
/// either template opts into them.
const SHARED_SYMBOLS: &[(&str, &str)] = &[
    ("KISEKI_QUALITY_LEVEL", "rendering profile quality tier"),
    ("KISEKI_ACCENT_PRIMARY", "primary accent color"),
    ("KISEKI_ACCENT_SECONDARY", "secondary accent color"),
    ("kiseki_narrow_factor", "narrow-pane aspect-ratio fade"),
];

/// Checks that a theme's GLSL and HLSL templates consume the same semantic
/// contract (declared `KISEKI_PARAM_*` parameters and shared core symbols).
///
/// Findings are warnings so existing/experimental packs still compile while
/// `kiseki theme validate` and CI catch accidental cross-platform drift.
pub fn check_shader_parity(theme: &ResolvedTheme, glsl: &str, hlsl: &str) -> Vec<Diagnostic> {
    let glsl_ids = collect_identifiers(glsl);
    let hlsl_ids = collect_identifiers(hlsl);
    let mut diagnostics = Vec::new();

    if let Some(shader) = theme.atmosphere.shader.as_ref() {
        for name in shader.params.keys() {
            // `narrowFadeAspect` is mapped to `KISEKI_NARROW_FADE_ASPECT` and
            // consumed indirectly by the injected `kiseki_narrow_factor` helper.
            if name == "narrowFadeAspect" {
                continue;
            }
            let macro_name = format!("KISEKI_PARAM_{}", to_macro_case(name));
            let in_glsl = glsl_ids.contains(&macro_name);
            let in_hlsl = hlsl_ids.contains(&macro_name);
            match (in_glsl, in_hlsl) {
                (true, false) => diagnostics.push(
                    Diagnostic::warning(
                        "shader.parity.param-missing-hlsl",
                        format!(
                            "theme param `{name}` (`{macro_name}`) is used in GLSL but not referenced in HLSL"
                        ),
                    )
                    .with_hint("wire the same KISEKI_PARAM_* macro into shaders/live.hlsl so Windows Terminal matches Ghostty"),
                ),
                (false, true) => diagnostics.push(
                    Diagnostic::warning(
                        "shader.parity.param-missing-glsl",
                        format!(
                            "theme param `{name}` (`{macro_name}`) is used in HLSL but not referenced in GLSL"
                        ),
                    )
                    .with_hint("wire the same KISEKI_PARAM_* macro into shaders/live.glsl so Ghostty matches Windows Terminal"),
                ),
                _ => {}
            }
        }
    }

    for (symbol, description) in SHARED_SYMBOLS {
        let in_glsl = glsl_ids.contains(*symbol);
        let in_hlsl = hlsl_ids.contains(*symbol);
        match (in_glsl, in_hlsl) {
            (true, false) => diagnostics.push(
                Diagnostic::warning(
                    "shader.parity.symbol-missing-hlsl",
                    format!(
                        "`{symbol}` ({description}) is used in GLSL but missing from HLSL"
                    ),
                )
                .with_hint(format!(
                    "mirror `{symbol}` handling in shaders/live.hlsl to keep rendering semantics aligned"
                )),
            ),
            (false, true) => diagnostics.push(
                Diagnostic::warning(
                    "shader.parity.symbol-missing-glsl",
                    format!(
                        "`{symbol}` ({description}) is used in HLSL but missing from GLSL"
                    ),
                )
                .with_hint(format!(
                    "mirror `{symbol}` handling in shaders/live.glsl to keep rendering semantics aligned"
                )),
            ),
            _ => {}
        }
    }

    if glsl_flips_screen_y(glsl) && !hlsl_flips_screen_y(hlsl) {
        diagnostics.push(
            Diagnostic::warning(
                "shader.parity.y-flip-mismatch",
                "GLSL template flips vertical screen coordinates (`1.0 - uv.y` / `iResolution.y - fragCoord.y`), while HLSL uses top-left coordinates directly",
            )
            .with_hint("Kiseki standardizes on a top-left origin (`uv.y = 0` at top) for both HLSL and Ghostty (auto-bridging Linux OpenGL); remove the extra Y flip in shaders/live.glsl"),
        );
    }

    diagnostics
}

/// Returns true when a shader template gates code on `KISEKI_QUALITY_LEVEL >= 3`
/// or `KISEKI_QUALITY_LEVEL == 3` (outside comments).
pub(crate) fn template_mentions_ultra_tier(source: &str) -> bool {
    let stripped = strip_comments(source);
    for line in stripped.lines() {
        let trimmed = line.trim_start();
        if !(trimmed.starts_with("#if ") || trimmed.starts_with("#elif ")) {
            continue;
        }
        let compact: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.contains("KISEKI_QUALITY_LEVEL>=3")
            || compact.contains("KISEKI_QUALITY_LEVEL==3")
            || compact.contains("3<=KISEKI_QUALITY_LEVEL")
            || compact.contains("3==KISEKI_QUALITY_LEVEL")
        {
            return true;
        }
    }
    false
}

/// Heuristic detector for manual bottom-left -> top-left Y flips in GLSL templates.
fn glsl_flips_screen_y(source: &str) -> bool {
    let stripped = strip_comments(source);
    let compact: String = stripped.chars().filter(|ch| !ch.is_whitespace()).collect();
    for pattern in [
        "1.0-uv.y",
        "1.-uv.y",
        "1.0-fragCoord.y",
        "iResolution.y-fragCoord.y",
        "res.y-fragCoord.y",
    ] {
        if compact.contains(pattern) {
            return true;
        }
    }
    false
}

fn hlsl_flips_screen_y(source: &str) -> bool {
    let stripped = strip_comments(source);
    let compact: String = stripped.chars().filter(|ch| !ch.is_whitespace()).collect();
    for pattern in [
        "1.0-uv.y",
        "1.0-tex.y",
        "Resolution.y-pos.y",
        "texSize.y-pos.y",
    ] {
        if compact.contains(pattern) {
            return true;
        }
    }
    false
}

fn collect_identifiers(source: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let stripped = strip_comments(source);
    let mut start: Option<usize> = None;
    for (index, ch) in stripped.char_indices() {
        let is_ident = ch.is_ascii_alphanumeric() || ch == '_';
        match (start, is_ident) {
            (None, true) if ch.is_ascii_alphabetic() || ch == '_' => start = Some(index),
            (Some(begin), false) => {
                out.insert(stripped[begin..index].to_string());
                start = None;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        out.insert(stripped[begin..].to_string());
    }
    out
}

fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_schema::ThemePack;
    use kiseki_types::RenderingProfile;

    fn pack(manifest: &str, tokens: &str) -> ResolvedTheme {
        let pack = ThemePack {
            manifest: serde_json::from_str(manifest).unwrap(),
            tokens: serde_json::from_str(tokens).unwrap(),
        };
        ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced)
    }

    #[test]
    fn all_official_themes_pass_shader_parity() {
        let fixtures = [
            (
                "nerv-eva",
                include_str!("../../../themes/nerv-eva/manifest.json"),
                include_str!("../../../themes/nerv-eva/tokens.json"),
                include_str!("../../../themes/nerv-eva/shaders/live.glsl"),
                include_str!("../../../themes/nerv-eva/shaders/live.hlsl"),
            ),
            (
                "kyoto-sakura",
                include_str!("../../../themes/kyoto-sakura/manifest.json"),
                include_str!("../../../themes/kyoto-sakura/tokens.json"),
                include_str!("../../../themes/kyoto-sakura/shaders/live.glsl"),
                include_str!("../../../themes/kyoto-sakura/shaders/live.hlsl"),
            ),
            (
                "shinkai-rain",
                include_str!("../../../themes/shinkai-rain/manifest.json"),
                include_str!("../../../themes/shinkai-rain/tokens.json"),
                include_str!("../../../themes/shinkai-rain/shaders/live.glsl"),
                include_str!("../../../themes/shinkai-rain/shaders/live.hlsl"),
            ),
            (
                "starlight-8bit",
                include_str!("../../../themes/starlight-8bit/manifest.json"),
                include_str!("../../../themes/starlight-8bit/tokens.json"),
                include_str!("../../../themes/starlight-8bit/shaders/live.glsl"),
                include_str!("../../../themes/starlight-8bit/shaders/live.hlsl"),
            ),
        ];
        for (id, manifest, tokens, glsl, hlsl) in fixtures {
            let theme = pack(manifest, tokens);
            let diagnostics = check_shader_parity(&theme, glsl, hlsl);
            let live = crate::hlsl::compile_hlsl_for(&theme, hlsl);
            assert!(
                live.source
                    .contains("imgUV = kiseki_wallpaper_uv(uv, texSize, imgSize,"),
                "{id} bypasses the theme wallpaper geometry"
            );
            assert!(
                diagnostics.is_empty(),
                "{id} has shader parity warnings: {diagnostics:#?}"
            );
        }
    }

    #[test]
    fn flags_missing_param_or_quality_tier_on_one_platform() {
        let theme = pack(
            include_str!("../../../themes/nerv-eva/manifest.json"),
            include_str!("../../../themes/nerv-eva/tokens.json"),
        );
        let glsl = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
#if KISEKI_QUALITY_LEVEL >= 2
    float s = KISEKI_PARAM_SCAN_PERIOD_SEC + kiseki_narrow_factor(iResolution.xy);
    fragColor = vec4(KISEKI_ACCENT_PRIMARY * s, 1.0);
#endif
}
"#;
        let hlsl = r#"
float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET {
    return float4(KISEKI_ACCENT_PRIMARY, 1.0);
}
"#;
        let diagnostics = check_shader_parity(&theme, glsl, hlsl);
        let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(
            codes.contains(&"shader.parity.param-missing-hlsl"),
            "{codes:?}"
        );
        assert!(
            codes.contains(&"shader.parity.symbol-missing-hlsl"),
            "{codes:?}"
        );
    }

    #[test]
    fn flags_glsl_only_vertical_y_flip_mismatch() {
        let theme = pack(
            include_str!("../../../themes/nerv-eva/manifest.json"),
            include_str!("../../../themes/nerv-eva/tokens.json"),
        );
        let glsl = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / max(iResolution.xy, vec2(1.0));
    float skyY = 1.0 - uv.y;
    fragColor = vec4(vec3(skyY), 1.0);
}
"#;
        let hlsl = r#"
float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET {
    float skyY = tex.y;
    return float4(skyY, skyY, skyY, 1.0);
}
"#;
        let diagnostics = check_shader_parity(&theme, glsl, hlsl);
        assert!(
            diagnostics
                .iter()
                .any(|d| d.code == "shader.parity.y-flip-mismatch"),
            "{diagnostics:#?}"
        );
    }
}
