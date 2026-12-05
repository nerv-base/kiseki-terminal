//! Community single-agent theme uplifter (`kiseki theme import`, RFC-0007 §7 Phase 3).
//!
//! Converts single-agent community themes (OpenCode JSON, Claude Code JSON, or
//! TextMate `.tmTheme` used by Codex CLI / bat) into standard, WCAG-compliant
//! cross-agent Kiseki v2 theme packs that pass `kiseki theme validate` out of
//! the box.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use kiseki_schema::{
    derive_agent, derive_diff, derive_markdown, derive_syntax, derive_ui, AgentTokenSurfaceMode,
    ClaudeCodeBase, ClaudeCodeOverrides, OpenCodeOverrides, PaletteTokens, PartialAgentTokens,
    PartialDiffTokens, PartialMarkdownTokens, PartialSyntaxTokens, PartialUiTokens,
};
use kiseki_types::{Appearance, Color, KisekiError, Result, ThemeCategory, ThemeId};
use serde_json::{json, Value};

use crate::scaffold::title_case_id;
use crate::validate::MAX_JSON_BYTES;

/// Supported external single-agent theme formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    ClaudeCode,
    OpenCode,
    TmTheme,
}

impl ImportFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::OpenCode => "opencode",
            Self::TmTheme => "tmtheme",
        }
    }

    pub const fn default_tuned_for(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::OpenCode => "opencode",
            Self::TmTheme => "codex",
        }
    }
}

impl FromStr for ImportFormat {
    type Err = KisekiError;

    fn from_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude-code" | "claude" => Ok(Self::ClaudeCode),
            "opencode" => Ok(Self::OpenCode),
            "tmtheme" | "codex" | "textmate" => Ok(Self::TmTheme),
            other => Err(KisekiError::other(format!(
                "unsupported import format {other:?}; expected claude-code, opencode, or tmtheme"
            ))),
        }
    }
}

/// Options for importing a third-party Coding Agent theme into a Kiseki theme pack.
#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub format: ImportFormat,
    pub source: PathBuf,
    pub id: Option<ThemeId>,
    pub name: Option<String>,
    pub author: String,
    pub category: ThemeCategory,
    pub force: bool,
}

/// Summary returned after importing and writing a Kiseki theme pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportResult {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub surface_mode: AgentTokenSurfaceMode,
    pub tuned_for: Vec<String>,
    pub root: PathBuf,
    pub files: Vec<String>,
    pub warnings: Vec<String>,
}

/// Reads an external theme file (bounded to 1 MiB) and writes a standard Kiseki
/// v2 theme pack to `target_dir`.
pub fn import_theme_pack(target_dir: &Path, options: &ImportOptions) -> Result<ImportResult> {
    let raw = read_source_bounded(&options.source)?;
    let mut extracted = match options.format {
        ImportFormat::OpenCode => parse_opencode(&raw)?,
        ImportFormat::ClaudeCode => parse_claude_code(&raw)?,
        ImportFormat::TmTheme => parse_tmtheme(&raw)?,
    };

    let stem = options
        .source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported-theme");
    let raw_name = options
        .name
        .clone()
        .or_else(|| extracted.name.clone())
        .unwrap_or_else(|| title_case_id(&sanitize_id_string(stem)));
    let id = match options.id.clone() {
        Some(id) => id,
        None => sanitize_theme_id(&raw_name),
    };
    let name = raw_name
        .chars()
        .filter(|ch| !ch.is_control())
        .take(64)
        .collect::<String>()
        .trim()
        .to_string();
    let name = if name.is_empty() {
        title_case_id(id.as_str())
    } else {
        name
    };

    if target_dir.exists() {
        if !target_dir.is_dir() {
            return Err(KisekiError::unsafe_path(
                target_dir.to_string_lossy(),
                "target path exists and is not a directory",
            ));
        }
        let non_empty = std::fs::read_dir(target_dir)
            .map_err(|error| KisekiError::io(target_dir, error))?
            .next()
            .is_some();
        if non_empty && !options.force {
            return Err(KisekiError::other(format!(
                "directory {} is not empty (pass --force to overwrite)",
                target_dir.display()
            )));
        }
    }

    let appearance = extracted.appearance;
    let mut warnings = std::mem::take(&mut extracted.warnings);
    let (mut palette, mut syntax, diff, ui, mut markdown, mut agent) =
        synthesize_layers(&extracted, appearance);

    // Ensure every WCAG required pair passes out of the box.
    repair_contrast(
        &mut palette,
        &mut syntax,
        &mut markdown,
        &mut agent,
        &mut warnings,
    );

    let tuned_for = vec![options.format.default_tuned_for().to_string()];
    let manifest_json = render_manifest(
        &id,
        &name,
        &options.author,
        appearance,
        options.category,
        &tuned_for,
        options.format,
    );
    let tokens_json = render_tokens(
        &id,
        &name,
        &palette,
        &syntax,
        &diff,
        &ui,
        &markdown,
        &agent,
        extracted.claude_overrides.as_ref(),
        extracted.opencode_overrides.as_ref(),
    );

    let planned = vec![
        ("manifest.json", manifest_json),
        ("tokens.json", tokens_json),
        ("LICENSE", render_license(&options.author)),
        (
            "CREDITS.md",
            render_credits(&id, &name, &options.author, options.format, &options.source),
        ),
        ("assets/logo.txt", render_logo(&name)),
    ];

    let mut written = Vec::with_capacity(planned.len());
    for (relative, contents) in planned {
        let dest = target_dir.join(relative);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|error| KisekiError::io(parent, error))?;
        }
        std::fs::write(&dest, contents.as_bytes())
            .map_err(|error| KisekiError::io(&dest, error))?;
        written.push(relative.to_string());
    }

    Ok(ImportResult {
        id: id.into_string(),
        name,
        appearance,
        surface_mode: agent.surface_mode,
        tuned_for,
        root: target_dir.to_path_buf(),
        files: written,
        warnings,
    })
}

fn read_source_bounded(path: &Path) -> Result<String> {
    let file = std::fs::File::open(path).map_err(|error| KisekiError::io(path, error))?;
    let mut bytes = Vec::new();
    file.take(MAX_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| KisekiError::io(path, error))?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err(KisekiError::security(format!(
            "source file {} exceeds {MAX_JSON_BYTES} byte limit",
            path.display()
        )));
    }
    String::from_utf8(bytes).map_err(|error| {
        KisekiError::schema(format!("{}: not valid UTF-8 ({error})", path.display()))
    })
}

/// Sanitized kebab-case string candidate for [`ThemeId`].
pub fn sanitize_id_string(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    while out.starts_with('-') || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        if out.starts_with('-') {
            out.remove(0);
        } else {
            out.insert_str(0, "t-");
            break;
        }
    }
    if out.len() < 2 {
        "imported-theme".to_string()
    } else if out.len() > 48 {
        out[..48].trim_end_matches('-').to_string()
    } else {
        out
    }
}

pub fn sanitize_theme_id(raw: &str) -> ThemeId {
    let candidate = sanitize_id_string(raw);
    ThemeId::new(&candidate).unwrap_or_else(|_| ThemeId::new("imported-theme").unwrap())
}

fn parse_hex_color(raw: &str) -> Option<Color> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let expanded = match hex.len() {
        3 => {
            let mut chars = hex.chars();
            let r = chars.next()?;
            let g = chars.next()?;
            let b = chars.next()?;
            format!("#{r}{r}{g}{g}{b}{b}")
        }
        6 => format!("#{hex}"),
        8 => format!("#{}", &hex[..6]),
        _ => return None,
    };
    expanded.parse::<Color>().ok()
}

#[derive(Debug, Default)]
struct ExtractedTheme {
    name: Option<String>,
    appearance: Appearance,
    surface_mode: AgentTokenSurfaceMode,
    base: Option<Color>,
    mantle: Option<Color>,
    crust: Option<Color>,
    surface0: Option<Color>,
    surface1: Option<Color>,
    surface2: Option<Color>,
    text_primary: Option<Color>,
    text_secondary: Option<Color>,
    text_muted: Option<Color>,
    accent_primary: Option<Color>,
    accent_secondary: Option<Color>,
    accent_tertiary: Option<Color>,
    error: Option<Color>,
    warning: Option<Color>,
    success: Option<Color>,
    info: Option<Color>,
    hint: Option<Color>,
    cursor: Option<Color>,
    selection_bg: Option<Color>,
    border: Option<Color>,
    border_focused: Option<Color>,
    syntax: PartialSyntaxTokens,
    diff: PartialDiffTokens,
    markdown: PartialMarkdownTokens,
    agent: PartialAgentTokens,
    claude_overrides: Option<ClaudeCodeOverrides>,
    opencode_overrides: Option<OpenCodeOverrides>,
    warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// 1. OpenCode JSON parser
// ---------------------------------------------------------------------------

fn parse_opencode(raw: &str) -> Result<ExtractedTheme> {
    let doc: Value = serde_json::from_str(raw)
        .map_err(|error| KisekiError::Json(format!("OpenCode theme JSON: {error}")))?;
    let defs: BTreeMap<String, String> = doc
        .get("defs")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let theme_obj = doc
        .get("theme")
        .and_then(Value::as_object)
        .ok_or_else(|| KisekiError::schema("OpenCode theme JSON must contain a `theme` object"))?;

    let resolve_raw = |key: &str, prefer_light: bool| -> Option<String> {
        let entry = theme_obj.get(key)?;
        let token = match entry {
            Value::String(s) => s.as_str(),
            Value::Object(map) => {
                if prefer_light {
                    map.get("light")
                        .or_else(|| map.get("dark"))
                        .and_then(Value::as_str)?
                } else {
                    map.get("dark")
                        .or_else(|| map.get("light"))
                        .and_then(Value::as_str)?
                }
            }
            _ => return None,
        };
        if token.eq_ignore_ascii_case("none") {
            return Some("none".to_string());
        }
        if let Some(def_val) = defs.get(token) {
            Some(def_val.clone())
        } else {
            Some(token.to_string())
        }
    };

    let bg_raw = resolve_raw("background", false);
    let transparent = bg_raw
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("none"));
    let base = bg_raw
        .as_deref()
        .and_then(parse_hex_color)
        .or_else(|| defs.get("base").and_then(|s| parse_hex_color(s)));

    let appearance = match base {
        Some(c) if c.relative_luminance() > 0.35 => Appearance::Light,
        Some(_) => Appearance::Dark,
        None => {
            let text_lum = resolve_raw("text", false)
                .as_deref()
                .and_then(parse_hex_color)
                .map(Color::relative_luminance)
                .unwrap_or(0.8);
            if text_lum < 0.25 {
                Appearance::Light
            } else {
                Appearance::Dark
            }
        }
    };
    let prefer_light = appearance == Appearance::Light;
    let color = |key: &str| -> Option<Color> {
        resolve_raw(key, prefer_light)
            .as_deref()
            .and_then(parse_hex_color)
    };

    let mut ex = ExtractedTheme {
        appearance,
        surface_mode: if transparent {
            AgentTokenSurfaceMode::Transparent
        } else {
            AgentTokenSurfaceMode::Solid
        },
        base,
        mantle: color("backgroundPanel")
            .or_else(|| defs.get("mantle").and_then(|s| parse_hex_color(s))),
        crust: defs.get("crust").and_then(|s| parse_hex_color(s)),
        surface0: color("backgroundElement")
            .or_else(|| defs.get("surface0").and_then(|s| parse_hex_color(s))),
        text_primary: color("text"),
        text_muted: color("textMuted"),
        accent_primary: color("primary"),
        accent_secondary: color("secondary"),
        accent_tertiary: color("accent"),
        error: color("error"),
        warning: color("warning"),
        success: color("success"),
        info: color("info"),
        border: color("border"),
        border_focused: color("borderActive"),
        ..Default::default()
    };

    ex.syntax = PartialSyntaxTokens {
        comment: color("syntaxComment"),
        keyword: color("syntaxKeyword"),
        function: color("syntaxFunction"),
        variable: color("syntaxVariable"),
        string: color("syntaxString"),
        number: color("syntaxNumber"),
        r#type: color("syntaxType"),
        operator: color("syntaxOperator"),
        punctuation: color("syntaxPunctuation"),
        ..Default::default()
    };
    ex.diff = PartialDiffTokens {
        add_fg: color("diffAdded"),
        add_bg: color("diffAddedBg"),
        delete_fg: color("diffRemoved"),
        delete_bg: color("diffRemovedBg"),
        inline_add_bg: color("diffHighlightAdded"),
        inline_delete_bg: color("diffHighlightRemoved"),
        context_fg: color("diffContext"),
        hunk_header_fg: color("diffHunkHeader"),
        ..Default::default()
    };
    ex.markdown = PartialMarkdownTokens {
        text: color("markdownText"),
        heading: color("markdownHeading"),
        code: color("markdownCode"),
        code_block_bg: color("markdownCodeBlock"),
        blockquote: color("markdownBlockQuote"),
        link: color("markdownLink"),
        strong: color("markdownStrong"),
        emph: color("markdownEmph"),
        hr: color("markdownHorizontalRule"),
    };
    ex.agent = PartialAgentTokens {
        surface_mode: Some(ex.surface_mode),
        assistant_accent: color("primary"),
        thinking_fg: color("textMuted"),
        permission_accent: color("warning"),
        prompt_border: color("borderActive"),
        shell_border: color("secondary"),
        ..Default::default()
    };

    let oc_ov = OpenCodeOverrides {
        diff_added_line_number_bg: color("diffAddedLineNumberBg"),
        diff_removed_line_number_bg: color("diffRemovedLineNumberBg"),
        background_menu: color("backgroundMenu"),
        border_subtle: color("borderSubtle"),
        selected_list_item_text: color("selectedListItemText"),
        thinking_opacity: theme_obj
            .get("thinkingOpacity")
            .and_then(Value::as_f64)
            .filter(|v| (0.0..=1.0).contains(v)),
    };
    if oc_ov.diff_added_line_number_bg.is_some()
        || oc_ov.diff_removed_line_number_bg.is_some()
        || oc_ov.background_menu.is_some()
        || oc_ov.border_subtle.is_some()
        || oc_ov.selected_list_item_text.is_some()
        || oc_ov.thinking_opacity.is_some()
    {
        ex.opencode_overrides = Some(oc_ov);
    }

    Ok(ex)
}

// ---------------------------------------------------------------------------
// 2. Claude Code JSON parser
// ---------------------------------------------------------------------------

fn parse_claude_code(raw: &str) -> Result<ExtractedTheme> {
    let doc: Value = serde_json::from_str(raw)
        .map_err(|error| KisekiError::Json(format!("Claude Code theme JSON: {error}")))?;
    let name = doc.get("name").and_then(Value::as_str).map(str::to_string);
    let base_str = doc
        .get("base")
        .and_then(Value::as_str)
        .unwrap_or("dark")
        .trim()
        .to_ascii_lowercase();
    let appearance = if base_str.starts_with("light") {
        Appearance::Light
    } else {
        Appearance::Dark
    };
    let transparent = base_str.ends_with("-ansi");
    let claude_base = match base_str.as_str() {
        "dark" => Some(ClaudeCodeBase::Dark),
        "light" => Some(ClaudeCodeBase::Light),
        "dark-ansi" => Some(ClaudeCodeBase::DarkAnsi),
        "light-ansi" => Some(ClaudeCodeBase::LightAnsi),
        "dark-daltonized" => Some(ClaudeCodeBase::DarkDaltonized),
        "light-daltonized" => Some(ClaudeCodeBase::LightDaltonized),
        _ => None,
    };

    let ov = doc.get("overrides").and_then(Value::as_object);
    let color = |key: &str| -> Option<Color> {
        ov.and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .and_then(parse_hex_color)
    };

    let mut ex = ExtractedTheme {
        name,
        appearance,
        surface_mode: if transparent {
            AgentTokenSurfaceMode::Transparent
        } else {
            AgentTokenSurfaceMode::Solid
        },
        text_primary: color("text"),
        text_secondary: color("inactive"),
        text_muted: color("subtle"),
        accent_primary: color("claude"),
        accent_secondary: color("bashBorder"),
        accent_tertiary: color("permission"),
        error: color("error"),
        warning: color("warning").or_else(|| color("permission")),
        success: color("success"),
        border_focused: color("promptBorder"),
        ..Default::default()
    };

    ex.diff = PartialDiffTokens {
        add_bg: color("diffAdded"),
        delete_bg: color("diffRemoved"),
        inline_add_bg: color("diffAddedWord"),
        inline_delete_bg: color("diffRemovedWord"),
        ..Default::default()
    };
    ex.agent = PartialAgentTokens {
        surface_mode: Some(ex.surface_mode),
        assistant_accent: color("claude"),
        thinking_fg: color("inactive"),
        permission_accent: color("permission"),
        prompt_border: color("promptBorder"),
        shell_border: color("bashBorder"),
        ..Default::default()
    };
    // Every key Claude Code 2.1.335 actually reads is carried across, so a
    // round-trip through `kiseki theme import` loses nothing. `secondaryText`
    // and `thinking` are absent on purpose: the host does not define them.
    ex.claude_overrides = Some(ClaudeCodeOverrides {
        base: claude_base,
        claude: color("claude"),
        claude_shimmer: color("claudeShimmer"),
        text: color("text"),
        inverse_text: color("inverseText"),
        inactive: color("inactive"),
        inactive_shimmer: color("inactiveShimmer"),
        subtle: color("subtle"),
        suggestion: color("suggestion"),
        remember: color("remember"),
        permission: color("permission"),
        permission_shimmer: color("permissionShimmer"),
        prompt_border: color("promptBorder"),
        prompt_border_shimmer: color("promptBorderShimmer"),
        bash_border: color("bashBorder"),
        plan_mode: color("planMode"),
        auto_accept: color("autoAccept"),
        ide: color("ide"),
        fast_mode: color("fastMode"),
        fast_mode_shimmer: color("fastModeShimmer"),
        effort_ultra: color("effortUltra"),
        success: color("success"),
        error: color("error"),
        warning: color("warning"),
        warning_shimmer: color("warningShimmer"),
        merged: color("merged"),
        diff_added: color("diffAdded"),
        diff_removed: color("diffRemoved"),
        diff_added_dimmed: color("diffAddedDimmed"),
        diff_removed_dimmed: color("diffRemovedDimmed"),
        diff_added_word: color("diffAddedWord"),
        diff_removed_word: color("diffRemovedWord"),
        user_message_background: color("userMessageBackground"),
        user_message_background_hover: color("userMessageBackgroundHover"),
        bash_message_background_color: color("bashMessageBackgroundColor"),
        memory_background_color: color("memoryBackgroundColor"),
        selection_bg: color("selectionBg"),
        composer_sidebar_background: color("composerSidebarBackground"),
        rate_limit_fill: color("rate_limit_fill"),
        rate_limit_empty: color("rate_limit_empty"),
        brief_label_you: color("briefLabelYou"),
        brief_label_claude: color("briefLabelClaude"),
    });

    Ok(ex)
}

// ---------------------------------------------------------------------------
// 3. TextMate `.tmTheme` XML plist parser (zero extra dependencies)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum PlistVal {
    Str(String),
    Dict(BTreeMap<String, PlistVal>),
    Array(Vec<PlistVal>),
}

fn parse_tmtheme(raw: &str) -> Result<ExtractedTheme> {
    let root = parse_plist_xml(raw)?;
    let PlistVal::Dict(top) = root else {
        return Err(KisekiError::schema(".tmTheme plist root must be a <dict>"));
    };

    let name = top.get("name").and_then(|v| match v {
        PlistVal::Str(s) => Some(s.clone()),
        _ => None,
    });
    let settings_list = top
        .get("settings")
        .and_then(|v| match v {
            PlistVal::Array(arr) => Some(arr.as_slice()),
            _ => None,
        })
        .ok_or_else(|| KisekiError::schema(".tmTheme plist must contain a `settings` array"))?;

    let mut global = BTreeMap::<String, String>::new();
    let mut scoped = Vec::<(String, BTreeMap<String, String>)>::new();

    for entry in settings_list {
        let PlistVal::Dict(item) = entry else {
            continue;
        };
        let Some(PlistVal::Dict(inner)) = item.get("settings") else {
            continue;
        };
        let mut flat = BTreeMap::new();
        for (k, v) in inner {
            if let PlistVal::Str(s) = v {
                flat.insert(k.clone(), s.clone());
            }
        }
        match item.get("scope") {
            Some(PlistVal::Str(scope)) if !scope.trim().is_empty() => {
                scoped.push((scope.to_ascii_lowercase(), flat));
            }
            _ => {
                global.extend(flat);
            }
        }
    }

    let gcolor = |key: &str| global.get(key).and_then(|s| parse_hex_color(s));
    let base = gcolor("background");
    let transparent = base.is_none();
    let fg = gcolor("foreground");
    let appearance = match base {
        Some(c) if c.relative_luminance() > 0.35 => Appearance::Light,
        Some(_) => Appearance::Dark,
        None => match fg {
            Some(c) if c.relative_luminance() < 0.25 => Appearance::Light,
            _ => Appearance::Dark,
        },
    };

    let scope_fg = |needles: &[&str]| -> Option<Color> {
        for needle in needles {
            for (scope, map) in &scoped {
                if scope.split(',').any(|part| part.trim().starts_with(needle)) {
                    if let Some(c) = map.get("foreground").and_then(|s| parse_hex_color(s)) {
                        return Some(c);
                    }
                }
            }
        }
        None
    };

    let mut ex = ExtractedTheme {
        name,
        appearance,
        surface_mode: if transparent {
            AgentTokenSurfaceMode::Transparent
        } else {
            AgentTokenSurfaceMode::Solid
        },
        base,
        surface0: gcolor("lineHighlight"),
        text_primary: fg,
        text_muted: gcolor("invisibles").or_else(|| scope_fg(&["comment"])),
        cursor: gcolor("caret"),
        selection_bg: gcolor("selection"),
        ..Default::default()
    };

    ex.syntax = PartialSyntaxTokens {
        comment: scope_fg(&["comment"]),
        keyword: scope_fg(&["keyword.control", "keyword", "storage.type", "storage"]),
        operator: scope_fg(&["keyword.operator"]),
        function: scope_fg(&["entity.name.function", "support.function"]),
        r#type: scope_fg(&["entity.name.type", "support.type", "entity.name.class"]),
        variable: scope_fg(&["variable.other", "variable"]),
        parameter: scope_fg(&["variable.parameter"]),
        string: scope_fg(&["string"]),
        number: scope_fg(&["constant.numeric"]),
        constant: scope_fg(&["constant.language", "constant"]),
        punctuation: scope_fg(&["punctuation"]),
        tag: scope_fg(&["entity.name.tag"]),
        attribute: scope_fg(&["entity.other.attribute-name"]),
        invalid: scope_fg(&["invalid"]),
        ..Default::default()
    };
    ex.diff = PartialDiffTokens {
        add_fg: scope_fg(&["markup.inserted"]),
        delete_fg: scope_fg(&["markup.deleted"]),
        change_fg: scope_fg(&["markup.changed"]),
        ..Default::default()
    };
    ex.markdown = PartialMarkdownTokens {
        heading: scope_fg(&["markup.heading"]),
        code: scope_fg(&["markup.inline.raw", "markup.raw"]),
        blockquote: scope_fg(&["markup.quote"]),
        link: scope_fg(&["markup.underline.link"]),
        ..Default::default()
    };
    ex.accent_primary = ex.syntax.function.or(ex.markdown.heading).or(ex.cursor);
    ex.accent_secondary = ex.syntax.keyword.or(ex.syntax.tag);
    ex.accent_tertiary = ex.syntax.r#type.or(ex.syntax.number);
    ex.success = ex.diff.add_fg.or(ex.syntax.string);
    ex.error = ex.diff.delete_fg.or(ex.syntax.invalid);
    ex.warning = ex.diff.change_fg.or(ex.syntax.r#type);
    ex.info = ex.syntax.function.or(ex.markdown.link);

    Ok(ex)
}

fn parse_plist_xml(raw: &str) -> Result<PlistVal> {
    let mut pos = raw
        .find("<plist")
        .ok_or_else(|| KisekiError::schema(".tmTheme file is missing <plist> root element"))?;
    let after_open = raw[pos..]
        .find('>')
        .ok_or_else(|| KisekiError::schema("malformed <plist> opening tag"))?;
    pos += after_open + 1;
    let (val, _) = parse_plist_value(raw, pos, 0)?;
    Ok(val)
}

fn skip_ws_and_comments(raw: &str, mut pos: usize) -> usize {
    loop {
        while pos < raw.len() && raw.as_bytes()[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if raw[pos..].starts_with("<!--") {
            if let Some(end) = raw[pos + 4..].find("-->") {
                pos += 4 + end + 3;
                continue;
            }
        }
        break;
    }
    pos
}

fn read_tag(raw: &str, pos: usize) -> Result<(&str, usize)> {
    let start = skip_ws_and_comments(raw, pos);
    if !raw[start..].starts_with('<') {
        return Err(KisekiError::schema("expected XML tag in .tmTheme plist"));
    }
    let rel_end = raw[start..]
        .find('>')
        .ok_or_else(|| KisekiError::schema("unterminated XML tag in .tmTheme plist"))?;
    let tag = raw[start + 1..start + rel_end].trim();
    Ok((tag, start + rel_end + 1))
}

fn parse_plist_value(raw: &str, pos: usize, depth: usize) -> Result<(PlistVal, usize)> {
    if depth > 32 {
        return Err(KisekiError::schema(".tmTheme plist nesting exceeds limit"));
    }
    let (tag, mut cur) = read_tag(raw, pos)?;
    if tag == "dict" {
        let mut map = BTreeMap::new();
        loop {
            let (next_tag, after_tag) = read_tag(raw, cur)?;
            if next_tag == "/dict" {
                return Ok((PlistVal::Dict(map), after_tag));
            }
            if next_tag != "key" {
                return Err(KisekiError::schema(format!(
                    "expected <key> inside <dict>, got <{next_tag}>"
                )));
            }
            let close_rel = raw[after_tag..]
                .find("</key>")
                .ok_or_else(|| KisekiError::schema("unterminated <key> in .tmTheme"))?;
            let key = xml_unescape(raw[after_tag..after_tag + close_rel].trim());
            cur = after_tag + close_rel + "</key>".len();
            let (val, next_pos) = parse_plist_value(raw, cur, depth + 1)?;
            map.insert(key, val);
            cur = next_pos;
        }
    } else if tag == "dict/" {
        return Ok((PlistVal::Dict(BTreeMap::new()), cur));
    } else if tag == "array" {
        let mut items = Vec::new();
        loop {
            let peek_pos = skip_ws_and_comments(raw, cur);
            if raw[peek_pos..].starts_with("</array>") {
                return Ok((PlistVal::Array(items), peek_pos + "</array>".len()));
            }
            let (val, next_pos) = parse_plist_value(raw, cur, depth + 1)?;
            items.push(val);
            cur = next_pos;
        }
    } else if tag == "array/" {
        return Ok((PlistVal::Array(Vec::new()), cur));
    } else if tag == "string" {
        let close_rel = raw[cur..]
            .find("</string>")
            .ok_or_else(|| KisekiError::schema("unterminated <string> in .tmTheme"))?;
        let text = xml_unescape(&raw[cur..cur + close_rel]);
        return Ok((PlistVal::Str(text), cur + close_rel + "</string>".len()));
    } else if tag == "string/" {
        return Ok((PlistVal::Str(String::new()), cur));
    } else if tag == "true/" || tag == "false/" {
        return Ok((PlistVal::Str(tag.trim_end_matches('/').to_string()), cur));
    } else if tag == "integer" || tag == "real" {
        let close = format!("</{tag}>");
        let close_rel = raw[cur..]
            .find(&close)
            .ok_or_else(|| KisekiError::schema(format!("unterminated <{tag}> in .tmTheme")))?;
        let text = raw[cur..cur + close_rel].trim().to_string();
        return Ok((PlistVal::Str(text), cur + close_rel + close.len()));
    }
    Err(KisekiError::schema(format!(
        "unsupported XML plist element <{tag}> in .tmTheme"
    )))
}

fn xml_unescape(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// ---------------------------------------------------------------------------
// Layer synthesis & automatic WCAG repair
// ---------------------------------------------------------------------------

fn synthesize_layers(
    ex: &ExtractedTheme,
    appearance: Appearance,
) -> (
    PaletteTokens,
    kiseki_schema::SyntaxTokens,
    kiseki_schema::DiffTokens,
    kiseki_schema::UiTokens,
    kiseki_schema::MarkdownTokens,
    kiseki_schema::AgentTokens,
) {
    let is_light = appearance == Appearance::Light;
    let base = ex.base.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0xF5, 0xF7, 0xFB)
        } else {
            Color::from_rgb(0x13, 0x17, 0x22)
        }
    });
    let deep_target = if is_light {
        Color::from_rgb(0xD8, 0xE0, 0xEC)
    } else {
        Color::from_rgb(0x05, 0x07, 0x0C)
    };
    let lift_target = if is_light {
        Color::from_rgb(0x1E, 0x26, 0x3A)
    } else {
        Color::from_rgb(0xE8, 0xEE, 0xFA)
    };

    let crust = ex
        .crust
        .unwrap_or_else(|| base.mix_oklch(deep_target, 0.35));
    let mantle = ex
        .mantle
        .unwrap_or_else(|| base.mix_oklch(deep_target, 0.18));
    let surface0 = ex
        .surface0
        .unwrap_or_else(|| base.mix_oklch(lift_target, 0.08));
    let surface1 = ex
        .surface1
        .unwrap_or_else(|| base.mix_oklch(lift_target, 0.14));
    let surface2 = ex
        .surface2
        .unwrap_or_else(|| base.mix_oklch(lift_target, 0.22));
    let overlay0 = base.mix_oklch(lift_target, 0.42);
    let overlay1 = base.mix_oklch(lift_target, 0.56);

    let text_primary = ex.text_primary.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x1A, 0x20, 0x30)
        } else {
            Color::from_rgb(0xE9, 0xEE, 0xF8)
        }
    });
    let text_secondary = ex
        .text_secondary
        .unwrap_or_else(|| text_primary.mix_oklch(base, 0.18));
    let text_muted = ex
        .text_muted
        .unwrap_or_else(|| text_primary.mix_oklch(base, 0.42));

    let accent_primary = ex.accent_primary.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x1D, 0x5F, 0xD1)
        } else {
            Color::from_rgb(0x74, 0xC7, 0xEC)
        }
    });
    let accent_secondary = ex.accent_secondary.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0xB5, 0x2B, 0x65)
        } else {
            Color::from_rgb(0xF5, 0xA9, 0xB8)
        }
    });
    let accent_tertiary = ex.accent_tertiary.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x6B, 0x38, 0xB8)
        } else {
            Color::from_rgb(0xB4, 0xBE, 0xFE)
        }
    });

    let error = ex.error.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0xC1, 0x28, 0x42)
        } else {
            Color::from_rgb(0xF3, 0x8B, 0xA8)
        }
    });
    let warning = ex.warning.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x94, 0x5B, 0x00)
        } else {
            Color::from_rgb(0xF9, 0xE2, 0xAF)
        }
    });
    let success = ex.success.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x1E, 0x7B, 0x46)
        } else {
            Color::from_rgb(0xA6, 0xE3, 0xA1)
        }
    });
    let info = ex.info.unwrap_or_else(|| {
        if is_light {
            Color::from_rgb(0x15, 0x65, 0xA8)
        } else {
            Color::from_rgb(0x89, 0xDC, 0xEB)
        }
    });
    let hint = ex.hint.unwrap_or(accent_tertiary);

    let cursor = ex.cursor.unwrap_or(accent_primary);
    let selection_bg = ex
        .selection_bg
        .unwrap_or_else(|| base.mix_oklch(accent_primary, 0.28));
    let match_bg = base.mix_oklch(warning, 0.25);

    let palette = PaletteTokens {
        surfaces: kiseki_schema::SurfaceTokens {
            crust,
            mantle,
            base,
            surface0,
            surface1,
            surface2,
            overlay0,
            overlay1,
        },
        text: kiseki_schema::TextTokens {
            primary: text_primary,
            secondary: text_secondary,
            muted: text_muted,
            inverse: base,
        },
        accents: kiseki_schema::AccentTokens {
            primary: accent_primary,
            secondary: accent_secondary,
            tertiary: accent_tertiary,
        },
        semantic: kiseki_schema::SemanticTokens {
            error,
            warning,
            success,
            info,
            hint,
        },
        interaction: kiseki_schema::InteractionTokens {
            cursor,
            cursor_text: base,
            selection_bg,
            selection_fg: text_primary,
            match_bg,
            match_fg: if is_light { text_primary } else { warning },
        },
        ansi: kiseki_schema::AnsiTokens {
            black: if is_light { text_primary } else { surface0 },
            red: error,
            green: success,
            yellow: warning,
            blue: info,
            magenta: accent_tertiary,
            cyan: accent_primary,
            white: if is_light { crust } else { text_secondary },
            bright_black: text_muted,
            bright_red: error.mix_oklch(lift_target, 0.16),
            bright_green: success.mix_oklch(lift_target, 0.16),
            bright_yellow: warning.mix_oklch(lift_target, 0.16),
            bright_blue: info.mix_oklch(lift_target, 0.16),
            bright_magenta: accent_tertiary.mix_oklch(lift_target, 0.16),
            bright_cyan: accent_primary.mix_oklch(lift_target, 0.16),
            bright_white: if is_light { base } else { text_primary },
        },
    };

    let syntax = derive_syntax(&palette, Some(&ex.syntax));
    let diff = derive_diff(&palette, Some(&ex.diff));
    let ui_partial = PartialUiTokens {
        border: ex.border,
        border_focused: ex.border_focused,
        ..Default::default()
    };
    let ui = derive_ui(&palette, Some(&ui_partial));
    let markdown = derive_markdown(&palette, &syntax, &ui, Some(&ex.markdown));
    let mut agent = derive_agent(&palette, &ui, false, Some(&ex.agent));
    agent.surface_mode = ex.surface_mode;

    (palette, syntax, diff, ui, markdown, agent)
}

fn repair_contrast(
    palette: &mut PaletteTokens,
    syntax: &mut kiseki_schema::SyntaxTokens,
    markdown: &mut kiseki_schema::MarkdownTokens,
    agent: &mut kiseki_schema::AgentTokens,
    warnings: &mut Vec<String>,
) {
    let base = palette.surfaces.base;
    let mut fix = |label: &str, fg: &mut Color, bg: Color, min_ratio: f64| {
        if fg.contrast_ratio(bg) < min_ratio {
            let before = *fg;
            *fg = fg.boost_contrast_to(bg, min_ratio + 0.15);
            if *fg != before {
                warnings.push(format!(
                    "adjusted {label} ({before} -> {}) to meet WCAG {min_ratio:.1}:1 contrast",
                    *fg
                ));
            }
        }
    };

    fix("text.primary", &mut palette.text.primary, base, 7.0);
    fix("text.secondary", &mut palette.text.secondary, base, 4.5);
    fix("text.muted", &mut palette.text.muted, base, 3.0);
    fix("syntax.comment", &mut syntax.comment, base, 3.0);
    fix("ansi.red", &mut palette.ansi.red, base, 3.0);
    fix("ansi.green", &mut palette.ansi.green, base, 3.0);
    fix("ansi.yellow", &mut palette.ansi.yellow, base, 3.0);
    fix("ansi.blue", &mut palette.ansi.blue, base, 3.0);
    fix("ansi.magenta", &mut palette.ansi.magenta, base, 3.0);
    fix("ansi.cyan", &mut palette.ansi.cyan, base, 3.0);
    let sel_bg = palette.interaction.selection_bg;
    fix(
        "interaction.selectionFg",
        &mut palette.interaction.selection_fg,
        sel_bg,
        4.5,
    );
    let cur_bg = palette.interaction.cursor;
    fix(
        "interaction.cursorText",
        &mut palette.interaction.cursor_text,
        cur_bg,
        4.5,
    );

    // Agent & Markdown WCAG gates (RFC-0007 §3.2)
    fix("agent.thinkingFg", &mut agent.thinking_fg, base, 3.0);
    let user_bg = agent.user_message_bg;
    fix(
        "agent.userMessageFg",
        &mut agent.user_message_fg,
        user_bg,
        4.5,
    );
    fix(
        "agent.assistantAccent",
        &mut agent.assistant_accent,
        base,
        3.0,
    );
    fix(
        "agent.permissionAccent",
        &mut agent.permission_accent,
        base,
        3.0,
    );
    let pending_bg = agent.tool_pending_bg;
    fix(
        "agent.toolTitleFg",
        &mut agent.tool_title_fg,
        pending_bg,
        4.5,
    );
    fix("markdown.heading", &mut markdown.heading, base, 4.5);
    let code_bg = markdown.code_block_bg;
    fix("markdown.code", &mut markdown.code, code_bg, 4.5);
    fix("markdown.blockquote", &mut markdown.blockquote, base, 3.0);
    fix("markdown.link", &mut markdown.link, base, 4.5);
}

// ---------------------------------------------------------------------------
// Pack emitters
// ---------------------------------------------------------------------------

fn render_manifest(
    id: &ThemeId,
    name: &str,
    author: &str,
    appearance: Appearance,
    category: ThemeCategory,
    tuned_for: &[String],
    format: ImportFormat,
) -> String {
    let manifest = json!({
        "schemaVersion": 1,
        "id": id.as_str(),
        "name": name,
        "subtitle": format!("{name} — Imported from {} for Kiseki v2", format.as_str()),
        "subtitleI18n": {
            "en": format!("{name} — Imported from {} for Kiseki v2", format.as_str()),
            "zh": format!("{name} — 从 {} 升维导入的 Kiseki v2 主题", format.as_str())
        },
        "version": "0.1.0",
        "appearance": appearance.as_str(),
        "category": category.as_str(),
        "tunedFor": tuned_for,
        "pairedTheme": null,
        "tags": [appearance.as_str(), "coding-agent", "imported", format.as_str()],
        "authors": [{ "name": author }],
        "license": "MIT",
        "creditsFile": "CREDITS.md",
        "layers": ["palette", "syntax", "ui", "markdown", "agent", "typography", "overrides"],
        "minEngineVersion": "2.0.0",
        "provenance": {
            "wallpaperOrigin": "none",
            "shaderOrigin": "none"
        }
    });
    serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".to_string()) + "\n"
}

#[allow(clippy::too_many_arguments)]
fn render_tokens(
    id: &ThemeId,
    name: &str,
    palette: &PaletteTokens,
    syntax: &kiseki_schema::SyntaxTokens,
    diff: &kiseki_schema::DiffTokens,
    ui: &kiseki_schema::UiTokens,
    markdown: &kiseki_schema::MarkdownTokens,
    agent: &kiseki_schema::AgentTokens,
    claude_ov: Option<&ClaudeCodeOverrides>,
    opencode_ov: Option<&OpenCodeOverrides>,
) -> String {
    let mut overrides = serde_json::Map::new();
    overrides.insert(
        "terminal".to_string(),
        json!({ "cursorShape": "block", "cursorBlink": false }),
    );
    overrides.insert(
        "prompt".to_string(),
        json!({
            "preset": "cinematic-line",
            "badgeText": id.as_str().chars().take(6).collect::<String>().to_uppercase(),
            "okLabel": format!("[{}]", id.as_str()),
            "errorLabel": "[ERR]",
            "promptSymbol": "❯",
            "consoleTitlePrefix": name,
            "segmentColors": {
                "badgeBg": palette.accents.primary.to_hex(),
                "badgeFg": palette.text.inverse.to_hex(),
                "pathBg": palette.surfaces.surface0.to_hex(),
                "pathFg": palette.text.primary.to_hex(),
                "gitBg": palette.surfaces.surface1.to_hex(),
                "gitFg": palette.accents.secondary.to_hex()
            }
        }),
    );
    overrides.insert(
        "fastfetch".to_string(),
        json!({
            "logoPath": "assets/logo.txt",
            "headerTitle": name,
            "fieldLabels": {
                "title": "HOST",
                "os": "OS",
                "shell": "SHELL",
                "terminal": "TERM",
                "cpu": "CPU",
                "memory": "MEM",
                "uptime": "UP"
            }
        }),
    );
    if let Some(cc) = claude_ov {
        if let Ok(val) = serde_json::to_value(cc) {
            overrides.insert("claudeCode".to_string(), val);
        }
    }
    if let Some(oc) = opencode_ov {
        if let Ok(val) = serde_json::to_value(oc) {
            overrides.insert("opencode".to_string(), val);
        }
    }

    let root = json!({
        "schemaVersion": 1,
        "palette": palette,
        "syntax": syntax,
        "diff": diff,
        "ui": ui,
        "markdown": markdown,
        "agent": agent,
        "typography": {
            "style": "modern",
            "families": ["jetbrains-mono-nf", "maple-mono-nf-cn"],
            "sizePt": 11.0,
            "lineHeight": 1.24,
            "weight": "normal",
            "ligatures": true
        },
        "overrides": Value::Object(overrides),
    });
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| "{}".to_string()) + "\n"
}

fn render_license(author: &str) -> String {
    format!(
        "MIT License\n\nCopyright (c) 2026 {author}\n\n\
Permission is hereby granted, free of charge, to any person obtaining a copy\n\
of this software and associated documentation files (the \"Software\"), to deal\n\
in the Software without restriction, including without limitation the rights\n\
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n\
copies of the Software, and to permit persons to whom the Software is\n\
furnished to do so, subject to the following conditions:\n\n\
The above copyright notice and this permission notice shall be included in all\n\
copies or substantial portions of the Software.\n\n\
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n\
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\n\
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.\n"
    )
}

fn render_credits(
    id: &ThemeId,
    name: &str,
    author: &str,
    format: ImportFormat,
    source: &Path,
) -> String {
    format!(
        "# Credits & Provenance — {name}\n\n\
- **Theme ID**: `{id}`\n\
- **Author**: {author}\n\
- **Imported From**: `{}` (`{}`)\n\
- **License**: MIT (update this file & `LICENSE` to match the upstream theme's original license before publishing)\n",
        format.as_str(),
        source
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("source")
    )
}

fn render_logo(name: &str) -> String {
    let label: String = name
        .chars()
        .filter(|ch| !ch.is_control())
        .take(20)
        .collect();
    format!(
        "  ╔════════════════════════╗\n\
  ║  ✦  KISEKI AGENT       ║\n\
  ║  {label:<20}  ║\n\
  ╚════════════════════════╝\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate_theme_dir;

    #[test]
    fn imports_opencode_transparent_theme_and_passes_validation() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("tokyo-glass.json");
        std::fs::write(
            &src,
            r##"{
              "defs": {
                "bg": "#1A1B26",
                "fg": "#C0CAF5",
                "blue": "#7AA2F7",
                "magenta": "#BB9AF7",
                "green": "#9ECE6A",
                "red": "#F7768E",
                "yellow": "#E0AF68",
                "muted": "#565F89"
              },
              "theme": {
                "background": "none",
                "backgroundPanel": "none",
                "text": "fg",
                "textMuted": "muted",
                "primary": "blue",
                "secondary": "magenta",
                "success": "green",
                "error": "red",
                "warning": "yellow",
                "markdownHeading": "blue",
                "syntaxKeyword": "magenta",
                "syntaxString": "green"
              }
            }"##,
        )
        .unwrap();

        let out = dir.path().join("out-opencode");
        let res = import_theme_pack(
            &out,
            &ImportOptions {
                format: ImportFormat::OpenCode,
                source: src,
                id: None,
                name: None,
                author: "Tester".into(),
                category: ThemeCategory::Agent,
                force: false,
            },
        )
        .unwrap();
        assert_eq!(res.id, "tokyo-glass");
        assert_eq!(res.surface_mode, AgentTokenSurfaceMode::Transparent);
        assert_eq!(res.tuned_for, vec!["opencode"]);

        let val = validate_theme_dir(&out).unwrap();
        assert!(val.is_valid(), "{:#?}", val.diagnostics);
    }

    #[test]
    fn imports_claude_code_ansi_theme_and_passes_validation() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("sakura-claude.json");
        std::fs::write(
            &src,
            r##"{
              "name": "Sakura Ink",
              "base": "light-ansi",
              "overrides": {
                "claude": "#B52B65",
                "text": "#1E2030",
                "secondaryText": "#3E455C",
                "promptBorder": "#B52B65",
                "bashBorder": "#1D5FD1",
                "permission": "#945B00",
                "thinking": "#5B667D",
                "success": "#1E7B46",
                "error": "#C12842"
              }
            }"##,
        )
        .unwrap();

        let out = dir.path().join("out-claude");
        let res = import_theme_pack(
            &out,
            &ImportOptions {
                format: ImportFormat::ClaudeCode,
                source: src,
                id: None,
                name: None,
                author: "Tester".into(),
                category: ThemeCategory::Agent,
                force: false,
            },
        )
        .unwrap();
        assert_eq!(res.id, "sakura-ink");
        assert_eq!(res.appearance, Appearance::Light);
        assert_eq!(res.surface_mode, AgentTokenSurfaceMode::Transparent);
        assert_eq!(res.tuned_for, vec!["claude-code"]);

        let val = validate_theme_dir(&out).unwrap();
        assert!(val.is_valid(), "{:#?}", val.diagnostics);
    }

    #[test]
    fn imports_tmtheme_and_passes_validation() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("nord-codex.tmTheme");
        std::fs::write(
            &src,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>name</key><string>Nord Codex</string>
  <key>settings</key>
  <array>
    <dict>
      <key>settings</key>
      <dict>
        <key>background</key><string>#2E3440</string>
        <key>foreground</key><string>#ECEFF4</string>
        <key>caret</key><string>#88C0D0</string>
        <key>selection</key><string>#434C5E</string>
      </dict>
    </dict>
    <dict>
      <key>scope</key><string>keyword, storage.type</string>
      <key>settings</key><dict><key>foreground</key><string>#81A1C1</string></dict>
    </dict>
    <dict>
      <key>scope</key><string>string</string>
      <key>settings</key><dict><key>foreground</key><string>#A3BE8C</string></dict>
    </dict>
    <dict>
      <key>scope</key><string>comment</string>
      <key>settings</key><dict><key>foreground</key><string>#616E88</string></dict>
    </dict>
  </array>
</dict>
</plist>"#,
        )
        .unwrap();

        let out = dir.path().join("out-tmtheme");
        let res = import_theme_pack(
            &out,
            &ImportOptions {
                format: ImportFormat::TmTheme,
                source: src,
                id: None,
                name: None,
                author: "Tester".into(),
                category: ThemeCategory::Agent,
                force: false,
            },
        )
        .unwrap();
        assert_eq!(res.id, "nord-codex");
        assert_eq!(res.appearance, Appearance::Dark);
        assert_eq!(res.surface_mode, AgentTokenSurfaceMode::Solid);
        assert_eq!(res.tuned_for, vec!["codex"]);

        let val = validate_theme_dir(&out).unwrap();
        assert!(val.is_valid(), "{:#?}", val.diagnostics);
    }
}
