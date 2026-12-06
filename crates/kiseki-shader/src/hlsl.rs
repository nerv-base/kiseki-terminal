//! HLSL template preprocessing and static validation (RFC-0004 §1, §3).
//!
//! `naga` has no HLSL frontend, so Windows Terminal shaders are validated by
//! (a) a real C-preprocessor pass that expands the `KISEKI_*` header exactly as
//! the driver would, and (b) structural + lexical gates on the expanded source:
//! the required Windows Terminal contract symbols, reversed `smoothstep`,
//! unguarded division, loop nesting and the TDR budgets.

use std::collections::HashMap;

use kiseki_types::{Diagnostic, RenderingProfile};

use crate::budget::Budget;
use crate::header::{HeaderParams, ShaderLanguage, HELPERS_HLSL};
use crate::lint::{
    lint_cleaned_with_budget, lint_with_budget, strip_comments_and_strings, SourceLint,
};
use crate::report::{ShaderReport, ShaderStage};

/// Symbols Windows Terminal's pixel-shader contract requires.
///
/// Missing any of these means WT will silently fall back to no shader, which is
/// exactly the failure mode `doctor` must catch.
pub const REQUIRED_SYMBOLS: &[(&str, &str)] = &[
    (
        "cbuffer PixelShaderSettings",
        "the PixelShaderSettings constant buffer",
    ),
    ("shaderTexture", "the t0 text layer texture"),
    ("imageTexture", "the t1 wallpaper layer texture"),
    ("samplerState", "the sampler state"),
    ("SV_TARGET", "the pixel-shader output semantic"),
    ("float4 main(", "the `float4 main(...)` entry point"),
];

/// A compiled HLSL program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlslProgram {
    /// Header + helpers + theme template, with macros expanded.
    pub source: String,
    /// The macro header, unexpanded, for diffing.
    pub header: String,
}

impl HlslProgram {
    pub fn as_str(&self) -> &str {
        &self.source
    }
}

fn assemble_hlsl(header: &str, template: &str) -> String {
    let mut raw = String::with_capacity(header.len() + template.len() + HELPERS_HLSL.len() + 128);
    raw.push_str(header);
    raw.push_str(HELPERS_HLSL);
    raw.push_str("\n// --- Theme template ------------------------------------------------\n");
    raw.push_str(template);
    raw
}

/// Preprocesses a theme HLSL template into a complete, macro-expanded program.
///
/// The header is prepended so theme code can use `KISEKI_*` macros, then the
/// whole document is run through a minimal C preprocessor. When the header
/// enables the Windows Terminal transparent overlay mode, the entry point is
/// wrapped with a delta-extraction bridge so static background pixels output
/// `alpha = 0` (letting Windows Terminal's full-bleed Acrylic and native
/// `backgroundImage` fill the entire window including `padding`), while live
/// shader effects and glyphs composite seamlessly on top.
pub fn compile_hlsl(header: &str, template: &str) -> HlslProgram {
    let raw = assemble_hlsl(header, template);
    let expanded = expand_macros(&raw);
    let source = if header_macro_value(header, "KISEKI_WT_OVERLAY_ENABLED") == Some("1") {
        let cleaned = strip_comments_and_strings(&expanded);
        wrap_main_with_wt_overlay_with_cleaned(header, &expanded, &cleaned).unwrap_or(expanded)
    } else {
        expanded
    };
    HlslProgram {
        source,
        header: header.to_string(),
    }
}

/// Returns the trimmed replacement text of `#define <name> <value>` in `header`.
fn header_macro_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("#define")?.trim_start();
        let tail = rest.strip_prefix(name)?;
        if tail.is_empty() || tail.starts_with(char::is_whitespace) {
            Some(tail.trim())
        } else {
            None
        }
    })
}

/// True when file-scope `source` defines `name` with the normalized parameter signature.
fn has_function_signature(source: &str, expected_name: &str, expected_sig: &str) -> bool {
    let bytes = source.as_bytes();
    let mut depth: i32 = 0;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'(' if depth == 0 => {
                if let Some((name, sig)) = definition_signature(source, index) {
                    if name == expected_name && sig == expected_sig {
                        return true;
                    }
                }
            }
            _ => {}
        }
        index += 1;
    }
    false
}

/// Wraps a top-level `float4 main(...) : SV_TARGET` entry point in a
/// transparent delta-overlay bridge for Windows Terminal.
///
/// Static background pixels (matching `lerp(KISEKI_BASE_BG, wall, bgOpacity)`)
/// emit `alpha = 0` so Windows Terminal's native Acrylic and full-bleed
/// `backgroundImage` render seamlessly across both `padding` and the text
/// viewport without any border cut-off or Acrylic double-stacking. Dynamic
/// effects (particles, glows, scanlines, ripples, glitches) are converted to
/// exact premultiplied alpha deltas behind crisp `shaderTexture` glyphs.
///
/// Returns `None` (leaving the shader untouched) when the template already
/// invokes `kiseki_wt_edge_fade` itself, lacks required bindings, or uses a
/// non-standard `main` signature (such as a custom struct input).
fn wrap_main_with_wt_overlay_with_cleaned(
    header: &str,
    source: &str,
    cleaned: &str,
) -> Option<String> {
    let base_bg = header_macro_value(header, "KISEKI_BASE_BG")?;
    let bg_opacity = header_macro_value(header, "KISEKI_BG_OPACITY")?;
    let has_wallpaper = header_macro_value(header, "KISEKI_WT_HAS_WALLPAPER") == Some("1");

    let template_marker = "// --- Theme template ------------------------------------------------";
    let template_offset = source.find(template_marker).unwrap_or(0);
    let template_cleaned = if cleaned.len() == source.len() {
        &cleaned[template_offset..]
    } else {
        cleaned
    };

    if contains_identifier(template_cleaned, "kiseki_wt_edge_fade")
        || !contains_identifier(cleaned, "kiseki_wt_edge_fade")
        || !contains_identifier(cleaned, "shaderTexture")
        || !contains_identifier(cleaned, "Scale")
    {
        return None;
    }

    let bytes = source.as_bytes();
    let mut index = 0usize;
    let mut depth = 0i32;
    let mut matched: Option<(usize, usize, Vec<String>, Vec<&'static str>)> = None;

    while index < bytes.len() {
        // Line comment
        if index + 1 < bytes.len() && bytes[index] == b'/' && bytes[index + 1] == b'/' {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        // Block comment
        if index + 1 < bytes.len() && bytes[index] == b'/' && bytes[index + 1] == b'*' {
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/') {
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            continue;
        }
        // String literal
        if bytes[index] == b'"' {
            index += 1;
            while index < bytes.len() && bytes[index] != b'"' {
                if bytes[index] == b'\\' {
                    index += 1;
                }
                index += 1;
            }
            index = (index + 1).min(bytes.len());
            continue;
        }
        match bytes[index] {
            b'{' => {
                depth += 1;
                index += 1;
                continue;
            }
            b'}' => {
                depth -= 1;
                index += 1;
                continue;
            }
            _ => {}
        }
        if depth == 0 && (bytes[index].is_ascii_alphabetic() || bytes[index] == b'_') {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            if &source[start..index] == "main" && preceded_by_ident(source, start, "float4") {
                if let Some((sig_end, stripped_params, forward_args)) =
                    parse_main_signature(source, index)
                {
                    if matched.is_some() {
                        // Multiple top-level `main` definitions: refuse to rewrite.
                        return None;
                    }
                    matched = Some((start, sig_end, stripped_params, forward_args));
                    index = sig_end;
                    continue;
                }
            }
            continue;
        }
        let ch = source[index..].chars().next()?;
        index += ch.len_utf8();
    }

    let (main_start, sig_end, stripped_params, forward_args) = matched?;
    let needs_tex = forward_args.contains(&"kiseki_tex");
    let wrapper_params = if needs_tex {
        "float4 kiseki_pos : SV_POSITION, float2 kiseki_tex : TEXCOORD"
    } else {
        "float4 kiseki_pos : SV_POSITION"
    };

    let sample_wallpaper = has_wallpaper
        && contains_identifier(cleaned, "imageTexture")
        && contains_identifier(cleaned, "samplerState")
        && contains_identifier(cleaned, "kiseki_wallpaper_uv");

    let static_bg_block = if sample_wallpaper {
        let wall_expr = if has_function_signature(
            template_cleaned,
            "kiseki_sample_wall",
            "float2,float2,float",
        ) {
            "kiseki_sample_wall(kiseki_imgUV, kiseki_imgSize, kiseki_tpp)"
        } else {
            "imageTexture.Sample(samplerState, kiseki_imgUV).rgb"
        };
        format!(
            concat!(
                "    float2 kiseki_uv = saturate(kiseki_pos.xy / kiseki_texSize);\n",
                "    float kiseki_imgW, kiseki_imgH;\n",
                "    imageTexture.GetDimensions(kiseki_imgW, kiseki_imgH);\n",
                "    float2 kiseki_imgSize = max(float2(kiseki_imgW, kiseki_imgH), float2(1.0, 1.0));\n",
                "    float kiseki_cov, kiseki_tpp;\n",
                "    float2 kiseki_imgUV = kiseki_wallpaper_uv(kiseki_uv, kiseki_texSize, kiseki_imgSize, kiseki_cov, kiseki_tpp);\n",
                "    float3 kiseki_rawWall = {wall_expr};\n",
                "    float kiseki_narrow = kiseki_narrow_factor(kiseki_texSize);\n",
                "    float kiseki_bgOp = {bg_opacity} * lerp(0.28, 1.0, kiseki_narrow) * kiseki_cov;\n",
                "    float3 kiseki_staticBg = lerp({base_bg}, kiseki_rawWall, kiseki_bgOp);\n",
            ),
            wall_expr = wall_expr,
            bg_opacity = bg_opacity,
            base_bg = base_bg,
        )
    } else {
        format!("    float3 kiseki_staticBg = {base_bg};\n")
    };

    let mut out = String::with_capacity(source.len() + 1400);
    out.push_str(&source[..main_start]);
    out.push_str("kiseki_theme_main(");
    out.push_str(&stripped_params.join(", "));
    out.push_str(") ");
    out.push_str(&source[sig_end..]);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        concat!(
            "\n// --- Kiseki Windows Terminal transparent overlay bridge --------------------\n",
            "float4 main({params}) : SV_TARGET {{\n",
            "    kiseki_wt_scale = max(Scale, 1.0);\n",
            "    float4 kiseki_color = kiseki_theme_main({args});\n",
            "    float kiseki_texW, kiseki_texH;\n",
            "    shaderTexture.GetDimensions(kiseki_texW, kiseki_texH);\n",
            "    float2 kiseki_texSize = max(float2(kiseki_texW, kiseki_texH), float2(1.0, 1.0));\n",
            "    float4 kiseki_term = shaderTexture.Load(int3(kiseki_pos.xy, 0));\n",
            "    float kiseki_bgA = max(kiseki_color.a - kiseki_term.a, 0.0);\n",
            "    float3 kiseki_bgRgb = max(kiseki_color.rgb - kiseki_term.rgb, float3(0.0, 0.0, 0.0));\n",
            "    float3 kiseki_animBg = saturate(kiseki_bgRgb / max(kiseki_bgA, 0.001));\n",
            "{static_bg_block}",
            "    float kiseki_edge = kiseki_wt_edge_fade(kiseki_pos.xy, kiseki_texSize, Scale);\n",
            "    float3 kiseki_rawDiff = abs(kiseki_animBg - kiseki_staticBg);\n",
            "    float kiseki_maxDiff = max(kiseki_rawDiff.r, max(kiseki_rawDiff.g, kiseki_rawDiff.b));\n",
            "    float kiseki_fxWeight = kiseki_edge * smoothstep(0.002, 0.012, kiseki_maxDiff);\n",
            "    float3 kiseki_target = lerp(kiseki_staticBg, kiseki_animBg, kiseki_fxWeight);\n",
            "    float3 kiseki_posNeed = max(kiseki_target - kiseki_staticBg, float3(0.0, 0.0, 0.0))\n",
            "        / max(float3(1.0, 1.0, 1.0) - kiseki_staticBg, float3(0.001, 0.001, 0.001));\n",
            "    float3 kiseki_negNeed = max(kiseki_staticBg - kiseki_target, float3(0.0, 0.0, 0.0))\n",
            "        / max(kiseki_staticBg, float3(0.001, 0.001, 0.001));\n",
            "    float3 kiseki_need = max(kiseki_posNeed, kiseki_negNeed);\n",
            "    float kiseki_fxA = saturate(max(kiseki_need.r, max(kiseki_need.g, kiseki_need.b)));\n",
            "    float3 kiseki_fxRgb = clamp(\n",
            "        kiseki_target - kiseki_staticBg * (1.0 - kiseki_fxA),\n",
            "        float3(0.0, 0.0, 0.0),\n",
            "        float3(kiseki_fxA, kiseki_fxA, kiseki_fxA)\n",
            "    );\n",
            "    float4 kiseki_out;\n",
            "    kiseki_out.rgb = kiseki_term.rgb + kiseki_fxRgb * (1.0 - kiseki_term.a);\n",
            "    kiseki_out.a = kiseki_term.a + kiseki_fxA * (1.0 - kiseki_term.a);\n",
            "    return saturate(kiseki_out);\n",
            "}}\n",
        ),
        params = wrapper_params,
        args = forward_args.join(", "),
        static_bg_block = static_bg_block,
    ));
    Some(out)
}

fn contains_identifier(source: &str, needle: &str) -> bool {
    source
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|token| token == needle)
}

fn preceded_by_ident(source: &str, before: usize, expected: &str) -> bool {
    let bytes = source.as_bytes();
    let mut cursor = before;
    while cursor > 0 && bytes[cursor - 1].is_ascii_whitespace() {
        cursor -= 1;
    }
    let end = cursor;
    while cursor > 0 && (bytes[cursor - 1].is_ascii_alphanumeric() || bytes[cursor - 1] == b'_') {
        cursor -= 1;
    }
    &source[cursor..end] == expected
}

/// Parses `(<params>) [: SV_TARGET] {` immediately after `main`, returning the
/// byte offset of `{`, the semantic-stripped parameter declarations, and the
/// wrapper arguments to forward into `kiseki_theme_main`.
fn parse_main_signature(
    source: &str,
    after_main: usize,
) -> Option<(usize, Vec<String>, Vec<&'static str>)> {
    let bytes = source.as_bytes();
    let mut cursor = skip_ws_and_comments(bytes, after_main);
    if bytes.get(cursor) != Some(&b'(') {
        return None;
    }
    let params_start = cursor + 1;
    cursor += 1;
    let mut parens = 1usize;
    while cursor < bytes.len() && parens > 0 {
        match bytes[cursor] {
            b'(' => parens += 1,
            b')' => parens -= 1,
            _ => {}
        }
        cursor += 1;
    }
    if parens != 0 {
        return None;
    }
    let params_raw = &source[params_start..cursor - 1];
    cursor = skip_ws_and_comments(bytes, cursor);
    if bytes.get(cursor) == Some(&b':') {
        cursor = skip_ws_and_comments(bytes, cursor + 1);
        let sem_start = cursor;
        while cursor < bytes.len()
            && (bytes[cursor].is_ascii_alphanumeric() || bytes[cursor] == b'_')
        {
            cursor += 1;
        }
        let sem = source[sem_start..cursor].to_ascii_uppercase();
        if sem != "SV_TARGET" && sem != "SV_TARGET0" {
            return None;
        }
        cursor = skip_ws_and_comments(bytes, cursor);
    }
    if bytes.get(cursor) != Some(&b'{') {
        return None;
    }

    let mut stripped_params = Vec::new();
    let mut forward_args = Vec::new();
    for part in split_top_level_commas(params_raw) {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let (decl, semantic) = part.split_once(':')?;
        let decl = decl.trim();
        if decl.is_empty() {
            return None;
        }
        if decl
            .split_whitespace()
            .any(|tok| tok == "out" || tok == "inout")
        {
            return None;
        }
        let arg = match semantic.trim().to_ascii_uppercase().as_str() {
            "SV_POSITION" => "kiseki_pos",
            "TEXCOORD" | "TEXCOORD0" => "kiseki_tex",
            _ => return None,
        };
        stripped_params.push(decl.to_string());
        forward_args.push(arg);
    }
    if stripped_params.is_empty() {
        return None;
    }
    Some((cursor, stripped_params, forward_args))
}

fn skip_ws_and_comments(bytes: &[u8], mut cursor: usize) -> usize {
    loop {
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor + 1 < bytes.len() && bytes[cursor] == b'/' && bytes[cursor + 1] == b'/' {
            cursor += 2;
            while cursor < bytes.len() && bytes[cursor] != b'\n' {
                cursor += 1;
            }
            continue;
        }
        if cursor + 1 < bytes.len() && bytes[cursor] == b'/' && bytes[cursor + 1] == b'*' {
            cursor += 2;
            while cursor + 1 < bytes.len() && !(bytes[cursor] == b'*' && bytes[cursor + 1] == b'/')
            {
                cursor += 1;
            }
            cursor = (cursor + 2).min(bytes.len());
            continue;
        }
        return cursor;
    }
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&input[start..]);
    out
}

/// Convenience: build the header for a theme and compile it.
pub fn compile_hlsl_for(theme: &kiseki_schema::ResolvedTheme, template: &str) -> HlslProgram {
    let header =
        crate::header::build_header(theme, HeaderParams::from_theme(theme), ShaderLanguage::Hlsl);
    compile_hlsl(&header, template)
}

/// GLSL vector types that HLSL never accepts.
const GLSL_VECTOR_TYPES: &[&str] = &["vec2", "vec3", "vec4"];

/// Keywords that look like a function call but are not definitions.
const NON_FUNCTION_KEYWORDS: &[&str] = &[
    "if", "for", "while", "switch", "do", "else", "return", "sizeof", "register", "cbuffer",
    "struct",
];

/// Rejects GLSL vector spellings, duplicate definitions and unexpanded macros
/// in a pre-stripped HLSL program.
fn lint_hlsl_structure_cleaned(cleaned: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    for (index, line) in cleaned.lines().enumerate() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        for token in line.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')) {
            if GLSL_VECTOR_TYPES.contains(&token) {
                diagnostics.push(
                    Diagnostic::error(
                        "shader.hlsl.glsl-type",
                        format!(
                            "line {}: `{token}` is a GLSL vector type; HLSL uses `{token}3`-style `float` vectors",
                            index + 1
                        ),
                    )
                    .with_hint("replace vec2/vec3/vec4 with float2/float3/float4"),
                );
            }
        }
    }

    for (name, first_line) in duplicate_functions(cleaned) {
        diagnostics.push(
            Diagnostic::error(
                "shader.hlsl.duplicate-function",
                format!(
                    "`{name}` is defined more than once (first at line {first_line}); the helper is already injected by Kiseki"
                ),
            )
            .with_hint("delete the template copy; `HELPERS_HLSL` already provides the shared helper"),
        );
    }

    diagnostics
}

/// Returns every function signature defined more than once at file scope, with
/// the line number of its first definition.
///
/// HLSL supports overloading, so two definitions only collide when both the
/// name *and* the normalized parameter types match (`float foo(float)` and
/// `float foo(float2)` are valid overloads).
fn duplicate_functions(source: &str) -> Vec<(String, usize)> {
    use std::collections::BTreeMap;

    let mut seen: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    let bytes = source.as_bytes();
    let mut depth: i32 = 0;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'(' if depth == 0 => {
                if let Some((name, signature)) = definition_signature(source, index) {
                    let line = line_number(source, index);
                    seen.entry((name, signature))
                        .and_modify(|entry| entry.1 += 1)
                        .or_insert((line, 1));
                }
            }
            _ => {}
        }
        index += 1;
    }
    seen.into_iter()
        .filter(|(_, (_, count))| *count > 1)
        .map(|((name, _), (line, _))| (name, line))
        .collect()
}

/// Normalizes a parameter list so parameter names and whitespace do not hide a
/// real redefinition (`float2 res` and `float2 x` are the same signature).
fn parameter_signature(params: &str) -> String {
    let mut types = Vec::new();
    let mut depth = 0usize;
    let mut current = String::new();
    for ch in params.chars() {
        match ch {
            '(' | '[' => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if depth == 0 => {
                types.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    types.push(current);
    if types.len() == 1 && types[0].trim().is_empty() {
        return String::new();
    }
    types
        .iter()
        .map(|param| {
            // Semantics annotate the return value, not the overload identity.
            let param = param.split(':').next().unwrap_or_default().trim();
            let tokens: Vec<&str> = param.split_whitespace().collect();
            let ty = if tokens.len() > 1 {
                &tokens[..tokens.len() - 1]
            } else {
                &tokens[..]
            };
            // In HLSL an omitted direction modifier defaults to `in`, so
            // `in float x` and `float y` have the exact same overload signature.
            let normalized: Vec<&str> = ty.iter().copied().filter(|token| *token != "in").collect();
            normalized.join(" ")
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// True when the `(` at `open` belongs to a function definition.
fn definition_signature(source: &str, open: usize) -> Option<(String, String)> {
    let bytes = source.as_bytes();
    let mut cursor = open;
    while cursor > 0 && bytes[cursor - 1].is_ascii_whitespace() {
        cursor -= 1;
    }
    let end = cursor;
    while cursor > 0 && (bytes[cursor - 1].is_ascii_alphanumeric() || bytes[cursor - 1] == b'_') {
        cursor -= 1;
    }
    if cursor == end {
        return None;
    }
    let name = source.get(cursor..end)?;
    if NON_FUNCTION_KEYWORDS.contains(&name) {
        return None;
    }
    // A definition is preceded by a return type (`float4 main(`, `float f(`).
    let mut before = cursor;
    while before > 0 && bytes[before - 1].is_ascii_whitespace() {
        before -= 1;
    }
    if before == 0 {
        return None;
    }
    let previous = bytes[before - 1];
    if !(previous.is_ascii_alphanumeric()
        || previous == b'_'
        || previous == b'*'
        || previous == b'>')
    {
        return None;
    }
    // The closing paren must be followed by `{` or a `: SEMANTIC` suffix.
    let mut closing = open + 1;
    let mut parens = 1usize;
    while closing < bytes.len() && parens > 0 {
        match bytes[closing] {
            b'(' => parens += 1,
            b')' => parens -= 1,
            _ => {}
        }
        closing += 1;
    }
    if parens != 0 {
        return None;
    }
    let rest = source.get(closing..)?;
    let rest = rest.trim_start();
    let is_definition = rest.starts_with('{') || rest.starts_with(':');
    if !is_definition {
        return None;
    }
    let params = source.get(open + 1..closing.saturating_sub(1))?;
    Some((name.to_string(), parameter_signature(params)))
}

fn line_number(source: &str, index: usize) -> usize {
    source.as_bytes()[..index.min(source.len())]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

/// Validates a theme HLSL template at a rendering profile.
pub fn validate_hlsl(theme: &kiseki_schema::ResolvedTheme, template: &str) -> ShaderReport {
    validate_and_compile_hlsl(theme, template).0
}

/// Validates and compiles a theme HLSL template in a single preprocessing pass.
pub fn validate_and_compile_hlsl(
    theme: &kiseki_schema::ResolvedTheme,
    template: &str,
) -> (ShaderReport, HlslProgram) {
    let budget = Budget::for_profile(theme.profile);
    let header =
        crate::header::build_header(theme, HeaderParams::from_theme(theme), ShaderLanguage::Hlsl);
    let raw = assemble_hlsl(&header, template);
    let (expanded, pp_diagnostics) = expand_macros_checked(&raw);
    let expanded_cleaned = strip_comments_and_strings(&expanded);

    let wrapped = if header_macro_value(&header, "KISEKI_WT_OVERLAY_ENABLED") == Some("1") {
        wrap_main_with_wt_overlay_with_cleaned(&header, &expanded, &expanded_cleaned)
    } else {
        None
    };

    let mut report = ShaderReport::new(ShaderStage::Hlsl, theme.profile);
    report.bytes = wrapped.as_ref().map_or(expanded.len(), String::len);

    // Structural contract checks run on the *template*, not the wrapper: the
    // wrapper cannot invent a missing `imageTexture` binding for WT.
    for (symbol, description) in REQUIRED_SYMBOLS {
        if !template.contains(symbol) {
            report.diagnostics.push(
                Diagnostic::error(
                    "shader.hlsl.missing-symbol",
                    format!("HLSL template is missing {description} (`{symbol}`)"),
                )
                .with_hint("copy the binding block from the theme template reference"),
            );
        }
    }

    if !template.contains("KISEKI_") {
        report.diagnostics.push(Diagnostic::warning(
            "shader.hlsl.hardcoded",
            "HLSL template references no KISEKI_* macro; colors and opacity may be hard-coded",
        ));
    }

    if theme.atmosphere.wallpaper.is_some() && !template.contains("kiseki_wallpaper_uv") {
        report.diagnostics.push(
            Diagnostic::warning(
                "shader.hlsl.wallpaper-uv-bypass",
                "HLSL template does not call `kiseki_wallpaper_uv(...)`; theme wallpaper fit/alignment will be ignored in live mode",
            )
            .with_hint("sample `imageTexture` with `kiseki_wallpaper_uv(uv, texSize, imgSize, coverage, texelPerPx)` so live mode matches static wallpaper geometry"),
        );
    }

    if theme.atmosphere.wallpaper.is_some() && !template.contains("KISEKI_BG_OPACITY") {
        report.diagnostics.push(
            Diagnostic::warning(
                "shader.hlsl.opacity-hardcoded",
                "HLSL template does not reference `KISEKI_BG_OPACITY`; `kiseki bg <opacity>` overrides will not affect the wallpaper layer",
            )
            .with_hint("blend `KISEKI_BASE_BG` and the wallpaper using `KISEKI_BG_OPACITY`"),
        );
    }

    if !template.contains("KISEKI_WINDOW_ALPHA") {
        report.diagnostics.push(
            Diagnostic::warning(
                "shader.hlsl.window-alpha-hardcoded",
                "HLSL template does not reference `KISEKI_WINDOW_ALPHA`; window opacity overrides will not match static mode",
            )
            .with_hint("composite the background layer with `KISEKI_WINDOW_ALPHA` in Porter-Duff Source-Over"),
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
                "HLSL template gates effects on `KISEKI_QUALITY_LEVEL >= 3` / `== 3`, but `tokens.json#atmosphere.shader.profiles` does not declare `\"ultra\"`",
            )
            .with_hint("add `\"profiles\": [\"eco\", \"balanced\", \"ultra\"]` to `tokens.json#atmosphere.shader` so `kiseki profile ultra` and validation exercise the Ultra tier"),
        );
    }

    report.diagnostics.extend(pp_diagnostics);

    let lint = lint_cleaned_with_budget(&expanded_cleaned, expanded.len(), budget);
    report
        .diagnostics
        .extend(lint.diagnostics.items.iter().cloned());
    report.lint = lint;

    // A preprocessor pass that leaves unknown identifiers behind is a strong
    // signal of a typo'd macro, which HLSL compilers report far less clearly.
    for diagnostic in lint_unresolved_macros_cleaned(&expanded_cleaned) {
        report.diagnostics.push(diagnostic);
    }

    for diagnostic in lint_hlsl_structure_cleaned(&expanded_cleaned) {
        report.diagnostics.push(diagnostic);
    }

    for diagnostic in lint_structure_cleaned(&expanded, &expanded_cleaned) {
        report.diagnostics.push(diagnostic);
    }

    // Also structurally verify the final bridged program (e.g. edge-feather
    // entry wrapper) so generated wrapper code never introduces syntax errors,
    // duplicate definitions, or unresolved macros.
    let final_source = match wrapped {
        Some(bridged) => {
            let bridged_cleaned = strip_comments_and_strings(&bridged);
            for diagnostic in lint_unresolved_macros_cleaned(&bridged_cleaned) {
                report.diagnostics.push(diagnostic);
            }
            for diagnostic in lint_hlsl_structure_cleaned(&bridged_cleaned) {
                report.diagnostics.push(diagnostic);
            }
            for diagnostic in lint_structure_cleaned(&bridged, &bridged_cleaned) {
                report.diagnostics.push(diagnostic);
            }
            bridged
        }
        None => expanded,
    };

    // No HLSL frontend exists in naga; a clean lint pass is the strongest
    // statement we can make, so record it explicitly.
    report.parsed = !report.has_fatal();
    report.validated = report.parsed;

    (
        report,
        HlslProgram {
            source: final_source,
            header,
        },
    )
}

/// Expands object-like `#define NAME value` macros and evaluates `#if`/`#elif`.
///
/// Deliberately minimal: Kiseki templates only use object-like macros and
/// integer `#if`/`#elif` conditions, so unsupported expressions are flagged
/// explicitly by [`expand_macros_checked`] instead of silently dropping active
/// branches.
pub fn expand_macros(source: &str) -> String {
    expand_macros_checked(source).0
}

/// Like [`expand_macros`], also returning blocking diagnostics for any
/// conditional directive or expression that could not be evaluated safely.
pub(crate) fn expand_macros_checked(source: &str) -> (String, Vec<Diagnostic>) {
    let mut macros: HashMap<&str, &str> = HashMap::with_capacity(32);
    let mut out = String::with_capacity(source.len() + 256);
    let mut diagnostics = Vec::new();
    // Each entry is `(parent_active, branch_active, any_branch_taken)`.
    let mut conditionals: Vec<(bool, bool, bool)> = Vec::new();
    let current_active = |stack: &Vec<(bool, bool, bool)>| {
        stack
            .last()
            .is_none_or(|(parent, branch, _)| *parent && *branch)
    };

    for (line_idx, line) in source.lines().enumerate() {
        let line_no = line_idx + 1;
        let trimmed = line.trim_start();

        if trimmed.starts_with('#') {
            if let Some(rest) = trimmed.strip_prefix("#define ") {
                if current_active(&conditionals) {
                    let rest = rest.trim();
                    let mut parts = rest.splitn(2, char::is_whitespace);
                    let name = parts.next().unwrap_or_default();
                    let value = parts.next().unwrap_or("1").trim();
                    if !name.contains('(') {
                        macros.insert(name, value);
                    }
                }
                out.push('\n');
                continue;
            }

            if let Some(rest) = trimmed.strip_prefix("#if ") {
                let parent = current_active(&conditionals);
                let branch = if parent {
                    match eval_condition(rest.trim(), &macros) {
                        Ok(value) => value,
                        Err(reason) => {
                            diagnostics.push(Diagnostic::error(
                                "shader.preprocessor.unsupported",
                                format!(
                                    "line {line_no}: unsupported `#if` expression `{}`: {reason}",
                                    rest.trim()
                                ),
                            ));
                            // Fail-safe for linting: keep checking the body rather than silently skipping it.
                            true
                        }
                    }
                } else {
                    false
                };
                conditionals.push((parent, branch, branch));
                out.push('\n');
                continue;
            }
            if let Some(name) = trimmed.strip_prefix("#ifdef ") {
                let parent = current_active(&conditionals);
                let branch = parent && macros.contains_key(name.trim());
                conditionals.push((parent, branch, branch));
                out.push('\n');
                continue;
            }
            if let Some(name) = trimmed.strip_prefix("#ifndef ") {
                let parent = current_active(&conditionals);
                let branch = parent && !macros.contains_key(name.trim());
                conditionals.push((parent, branch, branch));
                out.push('\n');
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#elif ") {
                if let Some((parent, _branch, taken)) = conditionals.pop() {
                    let next_branch = if parent && !taken {
                        match eval_condition(rest.trim(), &macros) {
                            Ok(value) => value,
                            Err(reason) => {
                                diagnostics.push(Diagnostic::error(
                                    "shader.preprocessor.unsupported",
                                    format!(
                                        "line {line_no}: unsupported `#elif` expression `{}`: {reason}",
                                        rest.trim()
                                    ),
                                ));
                                true
                            }
                        }
                    } else {
                        false
                    };
                    conditionals.push((parent, next_branch, taken || next_branch));
                }
                out.push('\n');
                continue;
            }
            if trimmed.starts_with("#elifdef ") || trimmed.starts_with("#elifndef ") {
                diagnostics.push(Diagnostic::error(
                    "shader.preprocessor.unsupported",
                    format!(
                        "line {line_no}: `{trimmed}` is not supported; use `#if` / `#elif` / `#else`"
                    ),
                ));
                if let Some((parent, _, taken)) = conditionals.pop() {
                    conditionals.push((parent, parent && !taken, true));
                }
                out.push('\n');
                continue;
            }
            if trimmed.starts_with("#else") {
                if let Some((parent, _branch, taken)) = conditionals.pop() {
                    conditionals.push((parent, parent && !taken, true));
                }
                out.push('\n');
                continue;
            }
            if trimmed.starts_with("#endif") {
                conditionals.pop();
                out.push('\n');
                continue;
            }
        }

        if !current_active(&conditionals) {
            out.push('\n');
            continue;
        }

        if macros.is_empty() {
            out.push_str(line);
        } else {
            expand_identifiers_into(line, &macros, &mut out);
        }
        out.push('\n');
    }

    (out, diagnostics)
}

fn expand_identifiers_into(line: &str, macros: &HashMap<&str, &str>, out: &mut String) {
    let bytes = line.as_bytes();
    let mut index = 0;
    let mut chunk_start = 0;
    while index < bytes.len() {
        let b = bytes[index];
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            let ident = &line[start..index];
            if let Some(value) = macros.get(ident) {
                if chunk_start < start {
                    out.push_str(&line[chunk_start..start]);
                }
                out.push_str(value);
                chunk_start = index;
            }
        } else {
            index += 1;
        }
    }
    if chunk_start < bytes.len() {
        out.push_str(&line[chunk_start..]);
    }
}

fn eval_condition(condition: &str, macros: &HashMap<&str, &str>) -> Result<bool, String> {
    let condition = strip_outer_parens(condition.trim());
    if condition.is_empty() {
        return Err("empty condition".to_string());
    }
    if let Some((lhs, rhs)) = split_top_level(condition, "||") {
        return Ok(eval_condition(lhs, macros)? || eval_condition(rhs, macros)?);
    }
    if let Some((lhs, rhs)) = split_top_level(condition, "&&") {
        return Ok(eval_condition(lhs, macros)? && eval_condition(rhs, macros)?);
    }
    if let Some(rest) = condition.strip_prefix('!') {
        if !rest.starts_with('=') {
            return Ok(!eval_condition(rest, macros)?);
        }
    }
    for (op, cmp) in [
        (">=", (|a: i64, b: i64| a >= b) as fn(i64, i64) -> bool),
        ("<=", |a, b| a <= b),
        ("==", |a, b| a == b),
        ("!=", |a, b| a != b),
        (">", |a, b| a > b),
        ("<", |a, b| a < b),
    ] {
        if let Some((lhs, rhs)) = split_top_level(condition, op) {
            let left = resolve_number(lhs.trim(), macros)?;
            let right = resolve_number(rhs.trim(), macros)?;
            return Ok(cmp(left, right));
        }
    }
    if let Some(rest) = condition.strip_prefix("defined") {
        let rest = rest.trim();
        let name = rest
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .unwrap_or(rest)
            .trim();
        if is_identifier(name) {
            return Ok(macros.contains_key(name));
        }
        return Err(format!("malformed defined({name})"));
    }
    Ok(resolve_number(condition, macros)? != 0)
}

fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim();
        if !(trimmed.starts_with('(') && trimmed.ends_with(')')) {
            return trimmed;
        }
        let mut depth = 0usize;
        let mut wraps_all = true;
        for (idx, ch) in trimmed.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && idx + 1 < trimmed.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all {
            s = &trimmed[1..trimmed.len() - 1];
        } else {
            return trimmed;
        }
    }
}

fn split_top_level<'a>(expr: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let bytes = expr.as_bytes();
    let op_bytes = op.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i + op_bytes.len() <= bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && &bytes[i..i + op_bytes.len()] == op_bytes => {
                // Avoid splitting `>=` / `<=` / `!=` / `==` on a 1-byte `>` / `<`.
                if op.len() == 1 {
                    let prev = i.checked_sub(1).map(|p| bytes[p]);
                    let next = bytes.get(i + 1).copied();
                    if matches!(next, Some(b'=') | Some(b'>') | Some(b'<'))
                        || matches!(prev, Some(b'>') | Some(b'<'))
                    {
                        i += 1;
                        continue;
                    }
                }
                return Some((&expr[..i], &expr[i + op_bytes.len()..]));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_identifier(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn resolve_number(token: &str, macros: &HashMap<&str, &str>) -> Result<i64, String> {
    let token = strip_outer_parens(token.trim());
    if let Ok(value) = token.parse::<i64>() {
        return Ok(value);
    }
    if is_identifier(token) {
        return match macros.get(token) {
            Some(value) => value
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("macro `{token}` expands to non-integer `{value}`")),
            // C/GLSL/HLSL preprocessor evaluates undefined identifiers in `#if` to 0.
            None => Ok(0),
        };
    }
    Err(format!("unsupported token `{token}`"))
}

/// Flags `KISEKI_*` identifiers that survived preprocessing, which always means
/// the macro name is misspelled.
fn lint_unresolved_macros_cleaned(cleaned: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (index, line) in cleaned.lines().enumerate() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let mut rest = line;
        while let Some(position) = rest.find("KISEKI_") {
            let tail = &rest[position + "KISEKI_".len()..];
            let name_len = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            let name = &tail[..name_len];
            diagnostics.push(Diagnostic::error(
                "shader.hlsl.unresolved-macro",
                format!(
                    "line {}: `KISEKI_{name}` is not a defined macro; check the name against the generated header",
                    index + 1
                ),
            ));
            rest = &tail[name_len..];
        }
    }
    diagnostics
}

/// Structural checks that a lexical linter cannot express, using a pre-stripped
/// buffer so braces and parens are counted in a single byte pass.
fn lint_structure_cleaned(source: &str, cleaned: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    let mut brace_depth: i64 = 0;
    let mut paren_depth: i64 = 0;
    for &byte in cleaned.as_bytes() {
        match byte {
            b'{' => brace_depth += 1,
            b'}' => brace_depth -= 1,
            b'(' => paren_depth += 1,
            b')' => paren_depth -= 1,
            _ => {}
        }
    }

    if brace_depth != 0 {
        diagnostics.push(Diagnostic::error(
            "shader.hlsl.unbalanced",
            "HLSL source has unbalanced braces",
        ));
    }
    if paren_depth != 0 {
        diagnostics.push(Diagnostic::error(
            "shader.hlsl.unbalanced",
            "HLSL source has unbalanced parentheses",
        ));
    }
    if !source.contains("return") {
        diagnostics.push(Diagnostic::error(
            "shader.hlsl.no-return",
            "HLSL pixel shader must return a color",
        ));
    }
    // Writing to a sampler or texture is never valid and signals a confused
    // template.
    for (needle, description) in [
        ("shaderTexture =", "assignment to shaderTexture"),
        ("imageTexture =", "assignment to imageTexture"),
    ] {
        if source.contains(needle) {
            diagnostics.push(Diagnostic::error(
                "shader.hlsl.invalid-write",
                format!("HLSL source contains an {description}"),
            ));
        }
    }

    diagnostics
}

/// Exposed for tests: lint a raw HLSL source without a theme.
pub fn lint_hlsl_source(source: &str, budget: Budget) -> SourceLint {
    lint_with_budget(source, budget)
}

#[cfg(test)]
fn lint_hlsl_structure(source: &str) -> Vec<Diagnostic> {
    lint_hlsl_structure_cleaned(&strip_comments_and_strings(source))
}

#[cfg(test)]
fn lint_structure(source: &str) -> Vec<Diagnostic> {
    lint_structure_cleaned(source, &strip_comments_and_strings(source))
}

#[cfg(test)]
fn brace_balance(source: &str) -> i64 {
    strip_comments_and_strings(source)
        .bytes()
        .fold(0i64, |d, b| match b {
            b'{' => d + 1,
            b'}' => d - 1,
            _ => d,
        })
}

#[cfg(test)]
fn paren_balance(source: &str) -> i64 {
    strip_comments_and_strings(source)
        .bytes()
        .fold(0i64, |d, b| match b {
            b'(' => d + 1,
            b')' => d - 1,
            _ => d,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::RenderingProfile;

    const NERV_EVA_HLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.hlsl");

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
    fn nerv_eva_hlsl_validates_at_every_dynamic_profile() {
        for profile in [
            RenderingProfile::Eco,
            RenderingProfile::Balanced,
            RenderingProfile::Ultra,
        ] {
            let report = validate_hlsl(&theme(profile), NERV_EVA_HLSL);
            let errors: Vec<String> = report
                .diagnostics
                .iter()
                .filter(|d| d.is_fatal())
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            assert!(errors.is_empty(), "{profile} -> {errors:#?}");
            assert!(report.is_ok());
        }
    }

    #[test]
    fn preprocessing_expands_every_macro() {
        let program = compile_hlsl_for(&theme(RenderingProfile::Balanced), NERV_EVA_HLSL);
        assert!(!program.source.contains("KISEKI_BASE_BG"));
        assert!(!program.source.contains("KISEKI_PARAM_SCAN_PERIOD_SEC"));
        assert!(
            program.source.contains("7.5000"),
            "scan period must be inlined"
        );
        assert!(
            program
                .source
                .contains("float3(0.043137, 0.035294, 0.039216)")
                || program.source.contains("0.043137")
        );
    }

    #[test]
    fn conditional_blocks_respect_the_quality_level() {
        let eco = compile_hlsl_for(&theme(RenderingProfile::Eco), NERV_EVA_HLSL);
        let ultra = compile_hlsl_for(&theme(RenderingProfile::Ultra), NERV_EVA_HLSL);
        // The glitch block is `#if KISEKI_QUALITY_LEVEL >= 2`.
        assert!(
            !eco.source.contains("glitchCycle"),
            "eco must compile the glitch block out"
        );
        assert!(ultra.source.contains("glitchCycle"));
    }

    #[test]
    fn macro_expansion_handles_conditionals() {
        let source = "#define LEVEL 1\n#if LEVEL >= 2\nhigh\n#else\nlow\n#endif\n";
        let expanded = expand_macros(source);
        assert!(expanded.contains("low"));
        assert!(!expanded.contains("\nhigh\n"));
    }

    #[test]
    fn reversed_smoothstep_is_rejected() {
        let template =
            NERV_EVA_HLSL.replace("smoothstep(0.81, 0.86, d)", "smoothstep(0.86, 0.81, d)");
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.smoothstep.reversed"));
    }

    #[test]
    fn missing_required_symbols_are_reported() {
        let template = "float4 main(float4 p : SV_POSITION) : SV_TARGET { return p; }";
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), template);
        assert!(report.has_fatal());
        let codes: Vec<&str> = report
            .diagnostics
            .iter()
            .filter(|d| d.is_fatal())
            .map(|d| d.code.as_str())
            .collect();
        assert!(codes.contains(&"shader.hlsl.missing-symbol"), "{codes:?}");
    }

    #[test]
    fn typo_d_macro_is_reported_as_unresolved() {
        let template =
            NERV_EVA_HLSL.replace("KISEKI_PARAM_HEX_CELL_PX", "KISEKI_PARAM_HEX_CELL_PXX");
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.unresolved-macro"));
    }

    #[test]
    fn unbalanced_braces_are_reported() {
        let template = format!("{NERV_EVA_HLSL}\n}}");
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.unbalanced"));
    }

    #[test]
    fn comment_braces_do_not_break_balance() {
        let source = "float4 main() : SV_TARGET { // }\n /* { */ return 0; }";
        assert_eq!(brace_balance(source), 0);
        assert_eq!(paren_balance(source), 0);
    }

    #[test]
    fn excessive_loop_budget_is_rejected_at_eco() {
        let template = NERV_EVA_HLSL.replace(
            "float narrow = kiseki_narrow_factor(texSize);",
            "float narrow = kiseki_narrow_factor(texSize);\n    for (int i = 0; i < 16; i++) { narrow += 0.001; }",
        );
        let report = validate_hlsl(&theme(RenderingProfile::Eco), &template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.budget.loop-iterations"));
    }

    #[test]
    fn compilation_is_deterministic() {
        let theme = theme(RenderingProfile::Ultra);
        assert_eq!(
            compile_hlsl_for(&theme, NERV_EVA_HLSL).source,
            compile_hlsl_for(&theme, NERV_EVA_HLSL).source
        );
    }

    #[test]
    fn bundled_hlsl_injects_the_helper_exactly_once() {
        let program = compile_hlsl_for(&theme(RenderingProfile::Balanced), NERV_EVA_HLSL);
        assert_eq!(
            program
                .source
                .matches("float kiseki_narrow_factor(float2 res)")
                .count(),
            1,
            "the helper must be injected once and never duplicated by the template"
        );
        assert!(program
            .source
            .contains("float3(0.043137, 0.035294, 0.039216)"));
        assert!(!program.source.contains("vec3("));
        assert!(lint_hlsl_structure(&program.source).is_empty());
    }

    #[test]
    fn a_duplicate_helper_definition_is_rejected() {
        let template = format!(
            "{NERV_EVA_HLSL}\nfloat kiseki_narrow_factor(float2 res) {{\n    return 1.0;\n}}\n"
        );
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report.has_fatal());
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.duplicate-function"));
    }

    #[test]
    fn valid_hlsl_overloads_are_not_duplicate_definitions() {
        let template = format!(
            "{NERV_EVA_HLSL}\nfloat kiseki_helper(float x) {{\n    return x;\n}}\nfloat kiseki_helper(float2 x) {{\n    return x.x;\n}}\n"
        );
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(!report.has_fatal(), "{:?}", report.diagnostics);
        assert!(!report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.duplicate-function"));
    }

    #[test]
    fn a_helper_redefinition_with_another_parameter_name_is_rejected() {
        let template = format!(
            "{NERV_EVA_HLSL}\nfloat kiseki_narrow_factor(float2 other) {{\n    return 1.0;\n}}\n"
        );
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.duplicate-function"));
    }

    #[test]
    fn glsl_vector_types_are_rejected_in_hlsl() {
        let template = NERV_EVA_HLSL.replace(
            "float3 animBg = lerp(KISEKI_BASE_BG, wall, bgOpacity);",
            "vec3 animBg = lerp(KISEKI_BASE_BG, wall, bgOpacity);",
        );
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report.has_fatal());
        let diagnostic = report
            .diagnostics
            .iter()
            .find(|d| d.code == "shader.hlsl.glsl-type")
            .expect("vec3 must be reported");
        assert!(diagnostic.message.contains("vec3"));
    }

    #[test]
    fn explicit_in_modifier_counts_as_duplicate_hlsl_definition() {
        let template = format!(
            "{NERV_EVA_HLSL}\nfloat kiseki_narrow_factor(in float2 other) {{\n    return 1.0;\n}}\n"
        );
        let report = validate_hlsl(&theme(RenderingProfile::Balanced), &template);
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.hlsl.duplicate-function"));
    }

    #[test]
    fn preprocessor_evaluates_elif_and_flags_unsupported_expressions() {
        let src = "#define KISEKI_QUALITY_LEVEL 2\n#if KISEKI_QUALITY_LEVEL >= 3\nint a = 3;\n#elif KISEKI_QUALITY_LEVEL == 2\nint a = 2;\n#else\nint a = 1;\n#endif\n";
        let (expanded, diagnostics) = expand_macros_checked(src);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert!(expanded.contains("int a = 2;"));
        assert!(!expanded.contains("int a = 3;"));
        assert!(!expanded.contains("int a = 1;"));

        let bad = "#define KISEKI_QUALITY_LEVEL 2\n#if KISEKI_QUALITY_LEVEL + 1 > 2\nint a = 1;\n#endif\n";
        let (_, bad_diags) = expand_macros_checked(bad);
        assert!(bad_diags
            .iter()
            .any(|d| d.code == "shader.preprocessor.unsupported"));
    }

    #[test]
    fn overlay_bridge_wraps_themes_and_aligns_padding() {
        let padded = compile_hlsl_for(&theme(RenderingProfile::Balanced), NERV_EVA_HLSL);
        assert!(padded
            .source
            .contains("float4 kiseki_theme_main(float4 pos, float2 tex) {"));
        assert!(padded.source.contains("float4 main(float4 kiseki_pos : SV_POSITION, float2 kiseki_tex : TEXCOORD) : SV_TARGET {"));
        assert!(padded.source.contains("kiseki_wt_scale = max(Scale, 1.0);"));
        assert!(padded
            .source
            .contains("kiseki_wt_edge_fade(kiseki_pos.xy, kiseki_texSize, Scale)"));
        assert!(padded.source.contains("kiseki_posNeed"));
        assert!(padded.source.contains("kiseki_negNeed"));
        assert!(lint_hlsl_structure(&padded.source).is_empty());
        assert!(lint_structure(&padded.source).is_empty());
        assert!(!crate::lint::lint_source(&padded.source).has_fatal());

        // Zero-padding themes still use the transparent overlay bridge (so
        // Acrylic never double-stacks), with padding & feather set to (0, 0).
        let mut zero_pack = pack();
        zero_pack
            .tokens
            .atmosphere
            .as_mut()
            .unwrap()
            .window
            .as_mut()
            .unwrap()
            .padding = Some(kiseki_schema::Padding { x: 0, y: 0 });
        let zero_theme = ResolvedTheme::from_pack(&zero_pack, RenderingProfile::Balanced);
        let unpadded = compile_hlsl_for(&zero_theme, NERV_EVA_HLSL);
        assert!(unpadded.source.contains("kiseki_theme_main"));
        assert!(unpadded
            .source
            .contains("float2(0.0, 0.0) * max(kiseki_wt_scale, 1.0)"));

        // Kyoto Sakura defines `kiseki_sample_wall(float2, float2, float)` and
        // the bridge reuses it so static pixels cancel cleanly to alpha 0.
        let sakura_hlsl = include_str!("../../../themes/kyoto-sakura/shaders/live.hlsl");
        let sakura_pack = ThemePack {
            manifest: serde_json::from_str(include_str!(
                "../../../themes/kyoto-sakura/manifest.json"
            ))
            .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/kyoto-sakura/tokens.json"))
                .unwrap(),
        };
        let sakura = ResolvedTheme::from_pack(&sakura_pack, RenderingProfile::Balanced);
        let compiled_sakura = compile_hlsl_for(&sakura, sakura_hlsl);
        assert!(compiled_sakura
            .source
            .contains("kiseki_sample_wall(kiseki_imgUV, kiseki_imgSize, kiseki_tpp)"));
        assert!(lint_hlsl_structure(&compiled_sakura.source).is_empty());
        assert!(!crate::lint::lint_source(&compiled_sakura.source).has_fatal());
    }

    #[test]
    fn edge_feather_bridge_respects_manual_opt_in_and_alt_signatures() {
        // Manual call to `kiseki_wt_edge_fade` inside the template must not double-wrap.
        let manual = NERV_EVA_HLSL.replace(
            "float4 bgPremul = float4(saturate(animBg) * KISEKI_WINDOW_ALPHA, KISEKI_WINDOW_ALPHA);",
            "float ef = kiseki_wt_edge_fade(pos.xy, texSize, Scale);\n    float4 bgPremul = float4(saturate(animBg) * KISEKI_WINDOW_ALPHA * ef, KISEKI_WINDOW_ALPHA * ef);",
        );
        let compiled_manual = compile_hlsl_for(&theme(RenderingProfile::Balanced), &manual);
        assert!(!compiled_manual.source.contains("kiseki_theme_main"));

        // Reversed parameter order with TEXCOORD0 forwards arguments in matching order.
        let reversed = NERV_EVA_HLSL.replace(
            "float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET {",
            "float4 main(float2 tex : TEXCOORD0, float4 pos : SV_POSITION) : SV_TARGET {",
        );
        let compiled_rev = compile_hlsl_for(&theme(RenderingProfile::Balanced), &reversed);
        assert!(compiled_rev
            .source
            .contains("float4 kiseki_theme_main(float2 tex, float4 pos) {"));
        assert!(compiled_rev
            .source
            .contains("kiseki_theme_main(kiseki_tex, kiseki_pos)"));

        // Single SV_POSITION parameter omits TEXCOORD from wrapper signature.
        let pos_only = NERV_EVA_HLSL.replace(
            "float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET {",
            "float4 main(float4 pos : SV_POSITION) : SV_TARGET {",
        );
        let compiled_pos = compile_hlsl_for(&theme(RenderingProfile::Balanced), &pos_only);
        assert!(compiled_pos
            .source
            .contains("float4 main(float4 kiseki_pos : SV_POSITION) : SV_TARGET {"));
        assert!(compiled_pos
            .source
            .contains("kiseki_theme_main(kiseki_pos)"));
    }
}
