//! Ghostty GLSL template compilation and `naga` validation (RFC-0004 §1, §3).
//!
//! Ghostty's ShaderToy-style post-processing shader receives the already
//! composited terminal texture as `iChannel0`. Ghostty itself supplies the
//! `#version`, the uniform/binding preamble and `main()`, so the emitted
//! artefact is only the Kiseki macro header, the shared helpers and the theme's
//! `mainImage` template. The Vulkan validation harness below is applied to a
//! throwaway copy that is handed to `naga` and is never shipped.

use kiseki_types::{Diagnostic, RenderingProfile};
use naga::valid::{Capabilities, ValidationFlags, Validator};

use crate::budget::Budget;
use crate::header::{GlslYOrigin, HeaderParams, ShaderLanguage, HELPERS_GLSL};
use crate::lint::{lint_with_budget, SourceLint};
use crate::report::{ShaderReport, ShaderStage};

/// The uniform block every Kiseki GLSL program shares with the host.
///
/// Ghostty exposes these as ShaderToy-style globals; declaring them as a
/// binding block is what `naga`'s Vulkan GLSL frontend accepts.
const FRAME_BLOCK: &str = r#"layout(set = 0, binding = 0) uniform KisekiFrame {
    vec3 iResolution;
    float iTime;
    vec4 iMouse;
    float iTimeDelta;
    int iFrame;
    float iFrameRate;
};
"#;

/// Channel bindings. `iChannel0` is a macro alias so theme code reads naturally.
const CHANNEL_BINDINGS: &str = r#"layout(set = 0, binding = 1) uniform texture2D kiseki_ch0_tex;
layout(set = 0, binding = 2) uniform sampler kiseki_ch0_smp;
#define iChannel0 sampler2D(kiseki_ch0_tex, kiseki_ch0_smp)
"#;

/// A compiled GLSL program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlslProgram {
    /// What Ghostty consumes: header + helpers + the theme's `mainImage`.
    pub source: String,
    /// Just the macro header, for diffing and debugging.
    pub header: String,
}

impl GlslProgram {
    /// The program text written to `generated/shaders/active.glsl`.
    pub fn as_str(&self) -> &str {
        &self.source
    }
}

/// Wraps a theme template into the artefact Ghostty loads for the canonical
/// top-left coordinate origin (macOS Metal).
///
/// `template` must define `mainImage(out vec4, in vec2)`. Ghostty provides its
/// own preamble and `main()`, so emitting either here would produce a shader
/// Ghostty cannot compile (duplicate `main`, conflicting `#version`).
pub fn compile_glsl(header: &str, template: &str) -> GlslProgram {
    compile_glsl_with_origin(header, template, GlslYOrigin::TopLeft)
}

/// Wraps a theme template for an explicit Ghostty host Y-origin.
///
/// - [`GlslYOrigin::TopLeft`] (macOS Metal, `custom_shader_y_is_down = true`):
///   emits the template directly with zero runtime overhead.
/// - [`GlslYOrigin::BottomLeft`] (Linux OpenGL, `custom_shader_y_is_down = false`):
///   injects a lightweight bridge so templates authored against Kiseki's
///   canonical top-left origin (`uv.y = 0` at top, `1` at bottom) render
///   identically on OpenGL without manual `1.0 - uv.y` flips.
pub fn compile_glsl_with_origin(
    header: &str,
    template: &str,
    y_origin: GlslYOrigin,
) -> GlslProgram {
    let mut source =
        String::with_capacity(header.len() + template.len() + HELPERS_GLSL.len() + 512);
    source.push_str(header);
    source.push_str(HELPERS_GLSL);
    match y_origin {
        GlslYOrigin::TopLeft => {
            source.push_str(
                "\n// --- Theme template ------------------------------------------------\n",
            );
            source.push_str(template);
        }
        GlslYOrigin::BottomLeft => {
            let rewritten = rewrite_template_for_bottom_left(template);
            source.push_str(
                "\n// --- Kiseki OpenGL bottom-left -> top-left bridge helpers -----------------\n\
                 vec4 kiseki_sample_ch0(vec2 uv) {\n\
                     return texture(iChannel0, vec2(uv.x, 1.0 - uv.y));\n\
                 }\n\
                 vec4 kiseki_sample_ch0(vec2 uv, float bias) {\n\
                     return texture(iChannel0, vec2(uv.x, 1.0 - uv.y), bias);\n\
                 }\n",
            );
            if rewritten.uses_lod {
                source.push_str(
                    "vec4 kiseki_sample_ch0_lod(vec2 uv, float lod) {\n\
                         return textureLod(iChannel0, vec2(uv.x, 1.0 - uv.y), lod);\n\
                     }\n",
                );
            }
            if rewritten.uses_fetch {
                source.push_str(
                    "vec4 kiseki_fetch_ch0(ivec2 coord, int lod) {\n\
                         int kiseki_h = max(int(iResolution.y), 1);\n\
                         return texelFetch(iChannel0, ivec2(coord.x, clamp(kiseki_h - 1 - coord.y, 0, kiseki_h - 1)), lod);\n\
                     }\n",
                );
            }
            source.push_str(
                "\n// --- Theme template ------------------------------------------------\n",
            );
            source.push_str(&rewritten.source);
            if !source.ends_with('\n') {
                source.push('\n');
            }
            source.push_str(
                "\n// --- Kiseki OpenGL bottom-left -> top-left entry bridge -------------------\n\
                 void mainImage(out vec4 fragColor, in vec2 fragCoord) {\n\
                     vec2 kiseki_res = max(iResolution.xy, vec2(1.0));\n\
                     kiseki_theme_mainImage(fragColor, vec2(fragCoord.x, kiseki_res.y - fragCoord.y));\n\
                 }\n",
            );
        }
    }

    GlslProgram {
        source,
        header: header.to_string(),
    }
}

struct BottomLeftRewrite {
    source: String,
    uses_lod: bool,
    uses_fetch: bool,
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Matches `(<ws>iChannel0<ws>,` starting at `start` (skipping leading whitespace)
/// and returns the byte offset immediately after the comma.
fn match_ichannel0_first_arg(bytes: &[u8], mut cursor: usize) -> Option<usize> {
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'(') {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    let arg_start = cursor;
    while cursor < bytes.len() && is_ident_continue(bytes[cursor]) {
        cursor += 1;
    }
    if &bytes[arg_start..cursor] != b"iChannel0" {
        return None;
    }
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b',') {
        return None;
    }
    Some(cursor + 1)
}

/// Comment- and string-aware rewrite used only on bottom-left OpenGL hosts.
fn rewrite_template_for_bottom_left(template: &str) -> BottomLeftRewrite {
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len() + 64);
    let mut uses_lod = false;
    let mut uses_fetch = false;
    let mut i = 0usize;

    while i < bytes.len() {
        // Line comment
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push_str(&template[start..i]);
            continue;
        }
        // Block comment
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push_str(&template[start..i]);
            continue;
        }
        // String literal
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push_str(&template[start..i]);
            continue;
        }
        // Identifier token
        if is_ident_start(bytes[i]) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let ident = &template[start..i];
            if ident == "mainImage" {
                out.push_str("kiseki_theme_mainImage");
                continue;
            }
            let replacement = match ident {
                "texture" | "texture2D" => Some(("kiseki_sample_ch0(", false, false)),
                "textureLod" => Some(("kiseki_sample_ch0_lod(", true, false)),
                "texelFetch" => Some(("kiseki_fetch_ch0(", false, true)),
                _ => None,
            };
            if let Some((bridge_call, is_lod, is_fetch)) = replacement {
                if let Some(after_comma) = match_ichannel0_first_arg(bytes, i) {
                    out.push_str(bridge_call);
                    uses_lod |= is_lod;
                    uses_fetch |= is_fetch;
                    i = after_comma;
                    continue;
                }
            }
            out.push_str(ident);
            continue;
        }
        // Copy a single UTF-8 scalar value verbatim.
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    BottomLeftRewrite {
        source: out,
        uses_lod,
        uses_fetch,
    }
}

/// Builds the complete Vulkan GLSL 450 program used **only** for `naga`,
/// reusing an already-compiled program body.
fn validation_source_from_compiled(compiled_source: &str) -> String {
    let mut source = String::with_capacity(compiled_source.len() + 512);
    source.push_str("#version 450\n");
    source.push_str("layout(location = 0) out vec4 kiseki_fragColor;\n");
    source.push_str(FRAME_BLOCK);
    source.push_str(CHANNEL_BINDINGS);
    source.push_str(compiled_source);
    source.push_str(
        r#"
// --- Kiseki validation entry point ---------------------------------------
void main() {
    vec4 kiseki_color;
    mainImage(kiseki_color, gl_FragCoord.xy);
    kiseki_fragColor = kiseki_color;
}
"#,
    );
    source
}

#[cfg(test)]
fn validation_source(header: &str, template: &str, y_origin: GlslYOrigin) -> String {
    let compiled = compile_glsl_with_origin(header, template, y_origin);
    validation_source_from_compiled(&compiled.source)
}

/// Convenience: build the header for a theme and compile it at a profile for
/// the canonical top-left coordinate origin (macOS Metal).
pub fn compile_glsl_for(theme: &kiseki_schema::ResolvedTheme, template: &str) -> GlslProgram {
    compile_glsl_for_origin(theme, template, GlslYOrigin::TopLeft)
}

/// Convenience: build the header for a theme and compile it for an explicit
/// Ghostty host Y-origin (macOS Metal vs Linux OpenGL).
pub fn compile_glsl_for_origin(
    theme: &kiseki_schema::ResolvedTheme,
    template: &str,
    y_origin: GlslYOrigin,
) -> GlslProgram {
    let header = crate::header::build_header_with_origin(
        theme,
        HeaderParams::from_theme(theme),
        ShaderLanguage::Glsl,
        y_origin,
    );
    compile_glsl_with_origin(&header, template, y_origin)
}

/// Validates a theme GLSL template at a rendering profile.
///
/// Runs, in order: source lint (UB + budgets), `naga` parse & validate for both
/// top-left (macOS Metal) and bottom-left (Linux OpenGL) host origins, and
/// entry-point / quality-contract checks.
pub fn validate_glsl(theme: &kiseki_schema::ResolvedTheme, template: &str) -> ShaderReport {
    validate_and_compile_glsl(theme, template, GlslYOrigin::TopLeft).0
}

/// Validates a theme GLSL template for both host Y-origins (in parallel) and
/// returns the compiled program for `y_origin` without redundant compilation.
pub fn validate_and_compile_glsl(
    theme: &kiseki_schema::ResolvedTheme,
    template: &str,
    y_origin: GlslYOrigin,
) -> (ShaderReport, GlslProgram) {
    let budget = Budget::for_profile(theme.profile);
    let params = HeaderParams::from_theme(theme);
    let top_header = crate::header::build_header_with_origin(
        theme,
        params,
        ShaderLanguage::Glsl,
        GlslYOrigin::TopLeft,
    );
    let top_program = compile_glsl_with_origin(&top_header, template, GlslYOrigin::TopLeft);

    let mut report = ShaderReport::new(ShaderStage::Glsl, theme.profile);
    // Lint the *preprocessed* program: a 16-iteration loop guarded by
    // `#if KISEKI_QUALITY_LEVEL >= 3` must not count against Eco's budget, and
    // unsupported `#if`/`#elif` syntax produces a blocking diagnostic instead
    // of silently skipping an active Ghostty branch.
    let (lint_source, pp_diagnostics) = crate::hlsl::expand_macros_checked(&top_program.source);
    report.diagnostics.extend(pp_diagnostics);
    report.lint = lint_with_budget(&lint_source, budget);
    report.bytes = top_program.source.len();

    // The theme template itself must declare the expected entry point; the
    // validation wrapper is not allowed to paper over a missing `mainImage`.
    if !template.contains("mainImage") {
        report.diagnostics.push(Diagnostic::error(
            "shader.glsl.entry-point",
            "GLSL template does not define `mainImage(out vec4, in vec2)`",
        ));
    }

    if template.contains("iChannel0") && !template.contains("kiseki_bg_mask") {
        report.diagnostics.push(
            Diagnostic::warning(
                "shader.glsl.missing-bg-mask",
                "GLSL template samples `iChannel0` without calling `kiseki_bg_mask()`",
            )
            .with_hint("multiply additive glow/overlay effects by `kiseki_bg_mask(term, uv)` so code glyphs stay crisp"),
        );
    }

    if crate::parity::template_mentions_ultra_tier(template)
        && !theme
            .declared_shader_profiles
            .contains(&RenderingProfile::Ultra)
    {
        report.diagnostics.push(
            Diagnostic::warning(
                "shader.profile.undeclared-ultra",
                "GLSL template gates effects on `KISEKI_QUALITY_LEVEL >= 3` / `== 3`, but `tokens.json#atmosphere.shader.profiles` does not declare `\"ultra\"`",
            )
            .with_hint("add `\"profiles\": [\"eco\", \"balanced\", \"ultra\"]` to `tokens.json#atmosphere.shader` so `kiseki profile ultra` and validation exercise the Ultra tier"),
        );
    }

    if report.lint.has_fatal() {
        // Parse errors after a known-fatal lint would only add noise.
        report
            .diagnostics
            .extend(report.lint.diagnostics.items.iter().cloned());
        let selected = match y_origin {
            GlslYOrigin::TopLeft => top_program,
            GlslYOrigin::BottomLeft => {
                let bottom_header = crate::header::build_header_with_origin(
                    theme,
                    params,
                    ShaderLanguage::Glsl,
                    GlslYOrigin::BottomLeft,
                );
                compile_glsl_with_origin(&bottom_header, template, GlslYOrigin::BottomLeft)
            }
        };
        return (report, selected);
    }

    report
        .diagnostics
        .extend(report.lint.diagnostics.items.iter().cloned());

    let bottom_header = crate::header::build_header_with_origin(
        theme,
        params,
        ShaderLanguage::Glsl,
        GlslYOrigin::BottomLeft,
    );
    let bottom_program =
        compile_glsl_with_origin(&bottom_header, template, GlslYOrigin::BottomLeft);

    let top_val = validation_source_from_compiled(&top_program.source);
    let bottom_val = validation_source_from_compiled(&bottom_program.source);

    // Both Y-origin variants are independent; validating them concurrently cuts
    // single-shader naga latency nearly in half on multi-core hosts.
    let (top_res, bottom_res) = std::thread::scope(|s| {
        let bottom_handle = s.spawn(|| parse_and_validate(&bottom_val));
        let top_res = parse_and_validate(&top_val);
        let bottom_res = bottom_handle
            .join()
            .unwrap_or_else(|_| Err("GLSL OpenGL bridge validation thread panicked".to_string()));
        (top_res, bottom_res)
    });

    match top_res {
        Ok(entry_points) => {
            if !entry_points.iter().any(|name| name == "main") {
                report.diagnostics.push(Diagnostic::error(
                    "shader.glsl.entry-point",
                    "compiled program has no `main` entry point",
                ));
            }
            match bottom_res {
                Ok(_) => {
                    report.parsed = true;
                    report.validated = true;
                }
                Err(message) => {
                    report.diagnostics.push(Diagnostic::error(
                        "shader.glsl.invalid-opengl-bridge",
                        format!("Linux OpenGL Y-origin bridge failed validation: {message}"),
                    ));
                }
            }
        }
        Err(message) => {
            report
                .diagnostics
                .push(Diagnostic::error("shader.glsl.invalid", message));
        }
    }

    let selected = match y_origin {
        GlslYOrigin::TopLeft => top_program,
        GlslYOrigin::BottomLeft => bottom_program,
    };
    (report, selected)
}

/// Parses and validates a complete GLSL 450 program with `naga`.
///
/// Returns the entry-point names on success, or a single-line message on
/// failure.
fn parse_and_validate(source: &str) -> Result<Vec<String>, String> {
    let mut frontend = naga::front::glsl::Frontend::default();
    let options = naga::front::glsl::Options {
        stage: naga::ShaderStage::Fragment,
        defines: Default::default(),
    };
    let module = frontend
        .parse(&options, source)
        .map_err(|errors| format!("GLSL parse failed: {errors:?}"))?;

    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
    validator
        .validate(&module)
        .map_err(|error| format!("GLSL validation failed: {error:?}"))?;

    Ok(module
        .entry_points
        .iter()
        .map(|entry| entry.name.clone())
        .collect())
}

/// Exposed for tests and tooling: lint a raw GLSL source without a theme.
pub fn lint_glsl_source(source: &str, budget: Budget) -> SourceLint {
    lint_with_budget(source, budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::ShaderStage;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::RenderingProfile;

    const NERV_EVA_GLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.glsl");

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

    #[test]
    fn nerv_eva_glsl_validates_at_every_dynamic_profile() {
        for profile in [
            RenderingProfile::Eco,
            RenderingProfile::Balanced,
            RenderingProfile::Ultra,
        ] {
            let theme = theme(profile);
            let report = validate_glsl(&theme, NERV_EVA_GLSL);
            let errors: Vec<String> = report
                .diagnostics
                .iter()
                .filter(|d| d.is_fatal())
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            assert!(errors.is_empty(), "{profile} -> {errors:#?}");
            assert!(report.parsed && report.validated, "{profile} not validated");
            assert_eq!(report.stage, ShaderStage::Glsl);
        }
    }

    #[test]
    fn compiled_program_is_a_ghostty_template() {
        let program = compile_glsl_for(&theme(RenderingProfile::Balanced), NERV_EVA_GLSL);
        // Ghostty wraps `mainImage` with its own preamble and `main()`.
        assert!(
            !program.source.contains("#version"),
            "{}...",
            &program.source[..80]
        );
        assert!(!program.source.contains("void main()"));
        assert!(!program.source.contains("kiseki_fragColor"));
        assert!(!program.source.contains("layout(set = 0, binding = 0)"));
        assert!(program.source.contains("mainImage"));
        assert!(program.source.contains("#define KISEKI_QUALITY_LEVEL 2"));
        assert!(program
            .source
            .contains("float kiseki_bg_mask(vec4 term, vec2 uv)"));
        assert!(program
            .source
            .contains("float kiseki_narrow_factor(vec2 res)"));
        assert!(program.header.contains("KISEKI_ACCENT_PRIMARY"));
        assert!(program.source.starts_with("// === Auto-generated"));
    }

    #[test]
    fn compilation_is_deterministic() {
        let theme = theme(RenderingProfile::Ultra);
        let first = compile_glsl_for(&theme, NERV_EVA_GLSL);
        let second = compile_glsl_for(&theme, NERV_EVA_GLSL);
        assert_eq!(first.source, second.source);
    }

    #[test]
    fn validation_wrapper_is_never_emitted() {
        let theme = theme(RenderingProfile::Balanced);
        let program = compile_glsl_for(&theme, NERV_EVA_GLSL);
        let wrapper = validation_source(
            &crate::header::build_header(
                &theme,
                HeaderParams::from_theme(&theme),
                ShaderLanguage::Glsl,
            ),
            NERV_EVA_GLSL,
            GlslYOrigin::TopLeft,
        );
        assert!(wrapper.starts_with("#version 450\n"));
        assert!(wrapper.contains("void main()"));
        assert!(!program.source.contains("void main()"));
        assert!(!program.source.contains("#version"));
    }

    #[test]
    fn quality_levels_change_the_compiled_output() {
        let eco = compile_glsl_for(&theme(RenderingProfile::Eco), NERV_EVA_GLSL);
        let ultra = compile_glsl_for(&theme(RenderingProfile::Ultra), NERV_EVA_GLSL);
        assert_ne!(eco.source, ultra.source);
        assert!(eco.source.contains("#define KISEKI_QUALITY_LEVEL 1"));
        assert!(ultra.source.contains("#define KISEKI_QUALITY_LEVEL 3"));
    }

    #[test]
    fn reversed_smoothstep_template_is_rejected() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    float d = smoothstep(0.86, 0.81, fragCoord.x);
    fragColor = vec4(d);
}
"#;
        let report = validate_glsl(&theme(RenderingProfile::Balanced), template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.smoothstep.reversed"));
        assert!(!report.parsed, "must not even attempt to parse");
    }

    #[test]
    fn syntax_error_template_is_rejected_by_naga() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = this_function_does_not_exist(fragCoord);
}
"#;
        let report = validate_glsl(&theme(RenderingProfile::Balanced), template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.glsl.invalid"));
    }

    #[test]
    fn missing_entry_point_is_rejected() {
        let report = validate_glsl(
            &theme(RenderingProfile::Balanced),
            "float unused() { return 1.0; }",
        );
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.glsl.entry-point"));
    }

    #[test]
    fn ungarded_division_template_is_rejected() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec4 term = texture(iChannel0, fragCoord);
    fragColor = vec4(term.rgb / term.a, 1.0);
}
"#;
        let report = validate_glsl(&theme(RenderingProfile::Balanced), template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.division.unguarded"));
    }

    #[test]
    fn excessive_sample_budget_is_rejected_at_eco() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord;
    vec4 a = texture(iChannel0, uv);
    vec4 b = texture(iChannel0, uv + 0.1);
    vec4 c = texture(iChannel0, uv + 0.2);
    vec4 d = texture(iChannel0, uv + 0.3);
    vec4 e = texture(iChannel0, uv + 0.4);
    fragColor = a + b + c + d + e;
}
"#;
        let report = validate_glsl(&theme(RenderingProfile::Eco), template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.budget.texture-samples"));
    }

    #[test]
    fn long_loop_is_rejected_at_eco_but_allowed_at_ultra() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec3 acc = vec3(0.0);
    for (int i = 0; i < 16; i++) {
        acc += texture(iChannel0, fragCoord + float(i) * 0.01).rgb;
    }
    fragColor = vec4(acc, 1.0);
}
"#;
        let eco = validate_glsl(&theme(RenderingProfile::Eco), template);
        assert!(eco.has_fatal(), "eco must reject a 16-iteration loop");
        let ultra = validate_glsl(&theme(RenderingProfile::Ultra), template);
        assert!(!ultra.has_fatal(), "{:?}", ultra.diagnostics);
    }

    #[test]
    fn profile_guarded_loop_is_linted_after_preprocessing() {
        let template = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec3 acc = vec3(0.0);
#if KISEKI_QUALITY_LEVEL >= 3
    for (int i = 0; i < 16; i++) {
        acc += texture(iChannel0, fragCoord + float(i) * 0.01).rgb;
    }
#endif
    fragColor = vec4(acc, 1.0);
}
"#;
        // The loop is compiled out at Eco, so its 16 iterations never count
        // against the 8-iteration budget.
        let eco = validate_glsl(&theme(RenderingProfile::Eco), template);
        assert!(!eco.has_fatal(), "{:?}", eco.diagnostics);
        assert!(!eco
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.budget.loop-iterations"));
        // At Ultra the loop exists and is within the high budget.
        let ultra = validate_glsl(&theme(RenderingProfile::Ultra), template);
        assert!(!ultra.has_fatal(), "{:?}", ultra.diagnostics);
        assert_eq!(ultra.lint.max_loop_iterations, Some(16));
    }

    #[test]
    fn bottom_left_opengl_bridge_wraps_entry_and_samples_cleanly() {
        let resolved = theme(RenderingProfile::Balanced);
        let program = compile_glsl_for_origin(&resolved, NERV_EVA_GLSL, GlslYOrigin::BottomLeft);
        assert!(program.source.contains("#define KISEKI_Y_IS_DOWN 0\n"));
        assert!(program.source.contains("vec4 kiseki_sample_ch0(vec2 uv)"));
        assert!(program
            .source
            .contains("void kiseki_theme_mainImage(out vec4 fragColor, in vec2 fragCoord)"));
        assert!(program.source.contains(
            "kiseki_theme_mainImage(fragColor, vec2(fragCoord.x, kiseki_res.y - fragCoord.y))"
        ));
        assert!(
            program.source.contains("kiseki_sample_ch0( uv)")
                || program.source.contains("kiseki_sample_ch0(uv)")
        );
        // Comments stay untouched.
        assert!(program
            .source
            .contains("wrapped by the generated main() shim"));

        // Every official theme validates through naga for both Metal (TopLeft) and OpenGL (BottomLeft).
        for (manifest, tokens, glsl) in [
            (
                include_str!("../../../themes/nerv-eva/manifest.json"),
                include_str!("../../../themes/nerv-eva/tokens.json"),
                include_str!("../../../themes/nerv-eva/shaders/live.glsl"),
            ),
            (
                include_str!("../../../themes/kyoto-sakura/manifest.json"),
                include_str!("../../../themes/kyoto-sakura/tokens.json"),
                include_str!("../../../themes/kyoto-sakura/shaders/live.glsl"),
            ),
            (
                include_str!("../../../themes/shinkai-rain/manifest.json"),
                include_str!("../../../themes/shinkai-rain/tokens.json"),
                include_str!("../../../themes/shinkai-rain/shaders/live.glsl"),
            ),
            (
                include_str!("../../../themes/starlight-8bit/manifest.json"),
                include_str!("../../../themes/starlight-8bit/tokens.json"),
                include_str!("../../../themes/starlight-8bit/shaders/live.glsl"),
            ),
        ] {
            let p = ThemePack {
                manifest: serde_json::from_str(manifest).unwrap(),
                tokens: serde_json::from_str(tokens).unwrap(),
            };
            let t = ResolvedTheme::from_pack(&p, RenderingProfile::Balanced);
            let report = validate_glsl(&t, glsl);
            assert!(
                report.is_ok(),
                "{}: {:?}",
                p.manifest.id,
                report.diagnostics
            );
        }
    }

    #[test]
    fn right_and_center_safe_zones_validate_with_naga() {
        for side in [
            kiseki_schema::SafeZoneSide::None,
            kiseki_schema::SafeZoneSide::Left,
            kiseki_schema::SafeZoneSide::Right,
            kiseki_schema::SafeZoneSide::Center,
        ] {
            let mut p = pack();
            p.tokens
                .atmosphere
                .as_mut()
                .unwrap()
                .wallpaper
                .as_mut()
                .unwrap()
                .code_safe_zone = Some(kiseki_schema::CodeSafeZone {
                side,
                start_x: 0.25,
                end_x: 0.75,
            });
            let t = ResolvedTheme::from_pack(&p, RenderingProfile::Balanced);
            let report = validate_glsl(&t, NERV_EVA_GLSL);
            assert!(report.is_ok(), "{side:?}: {:?}", report.diagnostics);
        }
    }
}
