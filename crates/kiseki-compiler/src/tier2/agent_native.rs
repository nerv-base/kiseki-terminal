//! Native JSON theme artefacts: Antigravity CLI, Pi, StepCode, Kimi Code and MiniMax Code.
//!
//! Pi, StepCode and MiniMax Code all validate their theme files with
//! `additionalProperties: false`, and Kimi Code silently drops colour keys it
//! does not know, so every renderer emits *exactly* the key set its host
//! accepts and nothing else.
//!
//! Values are derived from the resolved L1/L2 token layers plus the L5
//! `overrides.<agent>` leaves, then the raw `overrides.passthrough.<agent>`
//! document is deep-merged last. `serde_json::Map` is a `BTreeMap`, so object
//! keys come out in a stable sorted order and every artefact ends with a single
//! trailing newline.

use kiseki_schema::{PiOverrides, ResolvedTheme, StepCodeOverrides};
use kiseki_types::Color;
use serde_json::{json, Map, Value};

use super::{merge_passthrough, pretty_theme_json};

/// Pi's published theme schema.
const PI_SCHEMA: &str = "https://pi.dev/schemas/theme.schema.json";
/// StepCode ships its own copy of the forked schema inside its package.
const STEPCODE_SCHEMA: &str = "./theme-schema.json";
/// The theme id written into every native artefact. `system` is reserved by Pi,
/// and `dark` / `light` / `auto` are reserved by Kimi Code.
const THEME_ID: &str = "kiseki";

/// Antigravity CLI 1.6.1+ loads native schemes by name. In transparent
/// mode clear only the canvas and leave diff and search tints visible.
pub fn render_agy(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let a = &theme.agent;
    let d = &theme.diff;
    let s = &theme.syntax;
    let transparent = theme.effective_agent_surface.is_transparent();
    let mut doc = json!({
        "name": THEME_ID,
        "base": if transparent { "terminal" } else { theme.appearance.as_str() },
        "light": theme.appearance == kiseki_types::Appearance::Light,
        "paintScreen": !transparent,
        "cursor": p.interaction.cursor,
        "colors": {
            "bg": if transparent { "none".to_owned() } else { p.surfaces.base.to_hex() },
            "fg": p.text.primary,
            "accent": a.assistant_accent,
            "border": a.prompt_border,
            "userFg": a.user_message_fg,
            "agentFg": p.semantic.success,
            "addFg": d.add_fg,
            "addBg": d.add_bg,
            "addWordBg": d.inline_add_bg,
            "removeFg": d.delete_fg,
            "removeBg": d.delete_bg,
            "removeWordBg": d.inline_delete_bg,
            "lineNumFg": d.context_fg,
            "toolFg": a.tool_title_fg,
            "taskFg": theme.markdown.heading,
            "errorFg": p.semantic.error,
            "warningFg": p.semantic.warning,
            "linkFg": theme.markdown.link,
            "mutedFg": p.text.secondary,
            "dimFg": p.text.muted,
            "hoverBg": p.surfaces.surface0,
            "searchBg": p.interaction.match_bg,
            "searchActiveBg": p.interaction.selection_bg,
        },
        "code": {
            "keyword": s.keyword,
            "string": s.string,
            "comment": s.comment,
            "number": s.number,
            "type": s.type_,
            "func": s.function,
            "atom": s.constant,
            "variable": s.variable,
            "builtin": s.method,
            "operator": s.operator,
            "meta": s.macro_,
            "property": s.property,
            "tag": s.tag,
        }
    });
    merge_passthrough(&mut doc, passthrough_for(theme, "agy"));
    pretty_theme_json(&doc)
}

/// Pi's `colors` entries, in schema order, each a `"$<var>"` reference into the
/// flat `vars` map. 51 required + 5 optional = 56 keys.
const PI_COLOR_REFS: &[(&str, &str)] = &[
    ("accent", "accent"),
    ("border", "border"),
    ("borderAccent", "accent"),
    ("borderMuted", "muted"),
    ("success", "success"),
    ("error", "error"),
    ("warning", "warning"),
    ("muted", "muted"),
    ("dim", "dim"),
    ("text", "text"),
    ("thinkingText", "thinking"),
    ("selectedBg", "selectionBg"),
    ("userMessageBg", "userMessageBg"),
    ("userMessageText", "userMessageText"),
    ("customMessageBg", "customMessageBg"),
    ("customMessageText", "text"),
    ("customMessageLabel", "customMessageLabel"),
    ("toolPendingBg", "toolPendingBg"),
    ("toolSuccessBg", "toolSuccessBg"),
    ("toolErrorBg", "toolErrorBg"),
    ("toolTitle", "toolTitle"),
    ("toolOutput", "textSecondary"),
    ("mdHeading", "mdHeading"),
    ("mdLink", "mdLink"),
    ("mdLinkUrl", "mdLink"),
    ("mdCode", "mdCode"),
    ("mdCodeBlock", "mdCodeBlock"),
    ("mdCodeBlockBorder", "border"),
    ("mdQuote", "mdQuote"),
    ("mdQuoteBorder", "border"),
    ("mdHr", "mdHr"),
    ("mdListBullet", "secondary"),
    ("toolDiffAdded", "diffAdded"),
    ("toolDiffRemoved", "diffRemoved"),
    ("toolDiffContext", "diffContext"),
    ("syntaxComment", "syntaxComment"),
    ("syntaxKeyword", "syntaxKeyword"),
    ("syntaxFunction", "syntaxFunction"),
    ("syntaxVariable", "syntaxVariable"),
    ("syntaxString", "syntaxString"),
    ("syntaxNumber", "syntaxNumber"),
    ("syntaxType", "syntaxType"),
    ("syntaxOperator", "syntaxOperator"),
    ("syntaxPunctuation", "syntaxPunctuation"),
    ("thinkingOff", "muted"),
    ("thinkingMinimal", "muted"),
    ("thinkingLow", "textSecondary"),
    ("thinkingMedium", "thinking"),
    ("thinkingHigh", "thinkingBorder"),
    ("thinkingXhigh", "thinkingBorder"),
    ("bashMode", "shellBorder"),
    // Optional keys.
    ("scrollbarTrack", "muted"),
    ("scrollbarThumb", "text"),
    ("searchMatchBg", "selectionBg"),
    ("searchMatchText", "text"),
    ("thinkingMax", "thinkingMax"),
];

/// The five Pi `colors` keys that become `""` in transparent mode.
///
/// `""` is a documented Pi value meaning "terminal default", and it is accepted
/// for every token. Only these five are blanked: they are the canvas fills a
/// see-through terminal must not paint. `selectedBg`, `searchMatchBg`,
/// `mdCodeBlock` and `toolDiffAdded` / `toolDiffRemoved` stay real colours so
/// selection, search and diff highlighting remain legible against whatever the
/// terminal shows through.
const PI_TRANSPARENT_COLOR_KEYS: &[&str] = &[
    "userMessageBg",
    "customMessageBg",
    "toolPendingBg",
    "toolSuccessBg",
    "toolErrorBg",
];

/// Looks up `overrides.passthrough.<agent>`, applied last by every renderer.
fn passthrough_for<'a>(theme: &'a ResolvedTheme, agent: &str) -> Option<&'a Value> {
    theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.passthrough.as_ref())
        .and_then(|documents| documents.get(agent))
}

/// Writes a `#rrggbb` value under `key`.
fn insert_color(map: &mut Map<String, Value>, key: &str, color: Color) {
    map.insert(key.to_string(), Value::String(color.to_hex()));
}

/// Clamps a string to `max` characters.
///
/// MiniMax Code's Ajv schema rejects the *whole file* when `description` is
/// longer than 120 characters, so an over-long value is trimmed rather than
/// emitted verbatim.
fn clamp_chars(raw: &str, max: usize) -> String {
    raw.chars().take(max).collect()
}

/// Builds the shared Pi / StepCode theme document.
///
/// `ov` supplies the `overrides.pi` leaves; `stepcode_ov` is `Some` only for a
/// StepCode document, which is what makes the builder add the two StepCode-only
/// `colors` keys (`codeInlineBg`, `mdTableHeader`).
fn pi_theme_document(
    theme: &ResolvedTheme,
    ov: Option<&PiOverrides>,
    stepcode_ov: Option<&StepCodeOverrides>,
) -> Value {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let m = &theme.markdown;
    let a = &theme.agent;
    let u = &theme.ui;
    let transparent = theme.effective_agent_surface.is_transparent();

    let thinking_border = ov
        .and_then(|overrides| overrides.thinking_border)
        .unwrap_or(p.accents.tertiary);
    let custom_message_bg = ov
        .and_then(|overrides| overrides.custom_message_bg)
        .unwrap_or(p.surfaces.surface0);
    let custom_message_label = ov
        .and_then(|overrides| overrides.custom_message_label)
        .unwrap_or(p.accents.tertiary);
    // `thinkingMax` must never repeat `thinkingBorder`: when an author pins the
    // border to the warning colour the top level escalates to the error colour.
    let thinking_max = if thinking_border == p.semantic.warning {
        p.semantic.error
    } else {
        p.semantic.warning
    };

    // `vars` is a flat name -> `#rrggbb` map. Every `$name` reference emitted
    // below must exist here: a missing or cyclic reference invalidates the whole
    // theme. Unreferenced entries are harmless.
    let mut vars: Map<String, Value> = Map::new();
    for (name, color) in [
        ("base", p.surfaces.base),
        ("mantle", p.surfaces.mantle),
        ("surface0", p.surfaces.surface0),
        ("surface1", p.surfaces.surface1),
        ("overlay1", p.surfaces.overlay1),
        ("selectionBg", p.interaction.selection_bg),
        ("matchBg", p.interaction.match_bg),
        ("matchFg", p.interaction.match_fg),
        ("text", p.text.primary),
        ("textSecondary", p.text.secondary),
        ("muted", p.text.muted),
        ("dim", p.text.muted),
        ("accent", p.accents.primary),
        ("secondary", p.accents.secondary),
        ("tertiary", p.accents.tertiary),
        ("error", p.semantic.error),
        ("warning", p.semantic.warning),
        ("success", p.semantic.success),
        ("info", p.semantic.info),
        ("border", u.border),
        ("promptBorder", a.prompt_border),
        ("shellBorder", a.shell_border),
        ("thinking", a.thinking_fg),
        ("thinkingBorder", thinking_border),
        ("thinkingMax", thinking_max),
        ("userMessageBg", a.user_message_bg),
        ("userMessageText", a.user_message_fg),
        ("customMessageBg", custom_message_bg),
        ("customMessageLabel", custom_message_label),
        ("toolPendingBg", a.tool_pending_bg),
        ("toolSuccessBg", a.tool_success_bg),
        ("toolErrorBg", a.tool_error_bg),
        ("toolTitle", a.tool_title_fg),
        ("diffAdded", d.add_fg),
        ("diffRemoved", d.delete_fg),
        ("diffContext", d.context_fg),
        ("mdHeading", m.heading),
        ("mdLink", m.link),
        ("mdCode", m.code),
        ("mdCodeBlock", m.code_block_bg),
        ("mdQuote", m.blockquote),
        ("mdHr", m.hr),
        ("syntaxComment", s.comment),
        ("syntaxKeyword", s.keyword),
        ("syntaxFunction", s.function),
        ("syntaxVariable", s.variable),
        ("syntaxString", s.string),
        ("syntaxNumber", s.number),
        ("syntaxType", s.type_),
        ("syntaxOperator", s.operator),
        ("syntaxPunctuation", s.punctuation),
    ] {
        insert_color(&mut vars, name, color);
    }

    // In transparent mode the five canvas fills are emitted as the documented
    // empty string ("terminal default") instead of a `$var` reference; every
    // other entry keeps its real colour. See `PI_TRANSPARENT_COLOR_KEYS`.
    let mut colors: Map<String, Value> = Map::new();
    for (key, var) in PI_COLOR_REFS {
        let value = if transparent && PI_TRANSPARENT_COLOR_KEYS.contains(key) {
            String::new()
        } else {
            format!("${var}")
        };
        colors.insert((*key).to_string(), Value::String(value));
    }

    // StepCode-only additions. Both are literal hex rather than a `$var`
    // reference because `codeInlineBg` must be able to hold `""`, which a
    // `vars` entry (always 6-digit hex) can never express.
    if let Some(stepcode) = stepcode_ov {
        let code_inline_bg = stepcode.code_inline_bg.unwrap_or(m.code_block_bg);
        colors.insert(
            "codeInlineBg".to_string(),
            Value::String(if transparent {
                String::new()
            } else {
                code_inline_bg.to_hex()
            }),
        );
        insert_color(
            &mut colors,
            "mdTableHeader",
            stepcode.md_table_header.unwrap_or(m.heading),
        );
    }

    let mut doc: Map<String, Value> = Map::new();
    doc.insert("$schema".to_string(), json!(PI_SCHEMA));
    doc.insert("name".to_string(), json!(THEME_ID));
    doc.insert("appearance".to_string(), json!(theme.appearance.as_str()));
    doc.insert("vars".to_string(), Value::Object(vars));
    doc.insert("colors".to_string(), Value::Object(colors));
    doc.insert(
        "export".to_string(),
        json!({
            "pageBg": "$base",
            "cardBg": "$surface0",
            "infoBg": "$userMessageBg",
        }),
    );
    Value::Object(doc)
}

/// Renders `generated/agents/pi.json` (Pi 1.7.0, `~/.pi/agent/themes/kiseki.json`).
pub fn render_pi(theme: &ResolvedTheme) -> String {
    let pi_overrides = theme.overrides.as_ref().and_then(|o| o.pi.as_ref());
    let mut doc = pi_theme_document(theme, pi_overrides, None);
    merge_passthrough(&mut doc, passthrough_for(theme, "pi"));
    pretty_theme_json(&doc)
}

/// Renders `generated/agents/stepcode.json` (StepCode 0.1.9,
/// `~/.stepcode/agent/themes/kiseki.json`).
///
/// StepCode is a Pi fork: it takes the same document, minus the two keys its
/// schema does not have, plus the two it added. `overrides.pi` is applied
/// first and `overrides.stepcode` on top, so an author can target either.
pub fn render_stepcode(theme: &ResolvedTheme) -> String {
    let pi_overrides = theme.overrides.as_ref().and_then(|o| o.pi.as_ref());
    let stepcode_fallback = StepCodeOverrides::default();
    let stepcode_overrides = theme
        .overrides
        .as_ref()
        .and_then(|o| o.stepcode.as_ref())
        .unwrap_or(&stepcode_fallback);
    let mut doc = pi_theme_document(theme, pi_overrides, Some(stepcode_overrides));

    if let Some(root) = doc.as_object_mut() {
        // The StepCode schema has no `appearance` field.
        root.remove("appearance");
        root.insert("$schema".to_string(), json!(STEPCODE_SCHEMA));
        if let Some(colors) = root.get_mut("colors").and_then(Value::as_object_mut) {
            // `scrollbarTrack` does not exist in the StepCode schema. Its
            // `scrollbarThumb` fallback is `selectedBg`, not `text`, so the
            // thumb key itself is kept.
            colors.remove("scrollbarTrack");
        }
    }

    merge_passthrough(&mut doc, passthrough_for(theme, "stepcode"));
    pretty_theme_json(&doc)
}

/// Renders `generated/agents/kimi.json` (Kimi Code 2.9.0,
/// `~/.kimi-code/themes/kiseki.json`).
///
/// Kimi accepts only 6-digit hex — no `""`, no shorthand, no alpha — and an
/// invalid value makes the host silently skip that key. It also has no
/// background token at all, so **transparency is impossible**: solid colours
/// are emitted in both surface modes.
pub fn render_kimi(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let d = &theme.diff;
    let a = &theme.agent;
    let u = &theme.ui;
    let ov = theme.overrides.as_ref().and_then(|o| o.kimi.as_ref());

    // Exactly 19 colour tokens; each falls back to the `base` palette when
    // absent, so all 19 are always written.
    let mut colors: Map<String, Value> = Map::new();
    for (key, color) in [
        (
            "primary",
            ov.and_then(|o| o.primary).unwrap_or(p.accents.primary),
        ),
        (
            "accent",
            ov.and_then(|o| o.accent).unwrap_or(p.accents.secondary),
        ),
        ("text", ov.and_then(|o| o.text).unwrap_or(p.text.primary)),
        (
            "textStrong",
            ov.and_then(|o| o.text_strong).unwrap_or(p.text.primary),
        ),
        (
            "textDim",
            ov.and_then(|o| o.text_dim).unwrap_or(p.text.secondary),
        ),
        (
            "textMuted",
            ov.and_then(|o| o.text_muted).unwrap_or(p.text.muted),
        ),
        ("border", ov.and_then(|o| o.border).unwrap_or(u.border)),
        (
            "borderFocus",
            ov.and_then(|o| o.border_focus).unwrap_or(u.border_focused),
        ),
        (
            "success",
            ov.and_then(|o| o.success).unwrap_or(p.semantic.success),
        ),
        (
            "warning",
            ov.and_then(|o| o.warning).unwrap_or(p.semantic.warning),
        ),
        (
            "error",
            ov.and_then(|o| o.error).unwrap_or(p.semantic.error),
        ),
        (
            "diffAdded",
            ov.and_then(|o| o.diff_added).unwrap_or(d.add_fg),
        ),
        (
            "diffRemoved",
            ov.and_then(|o| o.diff_removed).unwrap_or(d.delete_fg),
        ),
        (
            "diffAddedStrong",
            ov.and_then(|o| o.diff_added_strong)
                .unwrap_or(d.inline_add_bg),
        ),
        (
            "diffRemovedStrong",
            ov.and_then(|o| o.diff_removed_strong)
                .unwrap_or(d.inline_delete_bg),
        ),
        (
            "diffGutter",
            ov.and_then(|o| o.diff_gutter).unwrap_or(p.text.muted),
        ),
        (
            "diffMeta",
            ov.and_then(|o| o.diff_meta).unwrap_or(p.text.muted),
        ),
        (
            "roleUser",
            ov.and_then(|o| o.role_user).unwrap_or(p.accents.tertiary),
        ),
        (
            "shellMode",
            ov.and_then(|o| o.shell_mode).unwrap_or(a.shell_border),
        ),
    ] {
        insert_color(&mut colors, key, color);
    }

    let mut doc: Map<String, Value> = Map::new();
    doc.insert("name".to_string(), json!(THEME_ID));
    doc.insert(
        "displayName".to_string(),
        json!(format!("Kiseki ({})", theme.name)),
    );
    doc.insert("base".to_string(), json!(theme.appearance.as_str()));
    doc.insert("colors".to_string(), Value::Object(colors));
    let mut doc = Value::Object(doc);

    merge_passthrough(&mut doc, passthrough_for(theme, "kimi"));
    pretty_theme_json(&doc)
}

/// Renders `generated/agents/minimax-code.json` (MiniMax Code 0.8.2,
/// `~/.minimax/tui/themes/kiseki.json`).
///
/// No `vars` block is emitted: MiniMax Code's `vars` entries may not reference
/// each other, so the indirection would buy nothing. **Transparency is
/// impossible** in 0.8.2 — an empty string is falsy there and silently falls
/// back to the appearance default instead of the terminal colour — so `""` is
/// never written and solid colours are emitted in both surface modes.
pub fn render_minimax_code(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let m = &theme.markdown;
    let a = &theme.agent;
    let u = &theme.ui;
    let ov = theme
        .overrides
        .as_ref()
        .and_then(|o| o.minimax_code.as_ref());

    // 20 colour tokens, all required by the emitted key set.
    let mut colors: Map<String, Value> = Map::new();
    for (key, color) in [
        (
            "brand",
            ov.and_then(|o| o.brand).unwrap_or(p.accents.primary),
        ),
        (
            "wordmarkHighlight",
            ov.and_then(|o| o.wordmark_highlight)
                .unwrap_or(p.accents.primary.mix_oklch(Color::WHITE, 0.25)),
        ),
        (
            "wordmarkShadow",
            ov.and_then(|o| o.wordmark_shadow)
                .unwrap_or(p.accents.primary.mix_oklch(p.surfaces.base, 0.45)),
        ),
        (
            "signal",
            ov.and_then(|o| o.signal).unwrap_or(p.semantic.warning),
        ),
        (
            "orbit",
            ov.and_then(|o| o.orbit).unwrap_or(p.accents.secondary),
        ),
        (
            "accent",
            ov.and_then(|o| o.accent).unwrap_or(p.accents.tertiary),
        ),
        (
            "markdownHeading",
            ov.and_then(|o| o.markdown_heading).unwrap_or(m.heading),
        ),
        (
            "markdownCode",
            ov.and_then(|o| o.markdown_code).unwrap_or(m.code),
        ),
        (
            "markdownLink",
            ov.and_then(|o| o.markdown_link).unwrap_or(m.link),
        ),
        (
            "userMessageBg",
            ov.and_then(|o| o.user_message_bg)
                .unwrap_or(a.user_message_bg),
        ),
        (
            "diffAddedBg",
            ov.and_then(|o| o.diff_added_bg).unwrap_or(d.add_bg),
        ),
        (
            "diffRemovedBg",
            ov.and_then(|o| o.diff_removed_bg).unwrap_or(d.delete_bg),
        ),
        ("text", ov.and_then(|o| o.text).unwrap_or(p.text.primary)),
        ("muted", ov.and_then(|o| o.muted).unwrap_or(p.text.muted)),
        (
            "dim",
            ov.and_then(|o| o.dim)
                .unwrap_or(p.text.muted.mix_oklch(p.surfaces.base, 0.40)),
        ),
        ("border", ov.and_then(|o| o.border).unwrap_or(u.border)),
        (
            "line",
            ov.and_then(|o| o.line).unwrap_or(p.surfaces.surface1),
        ),
        (
            "success",
            ov.and_then(|o| o.success).unwrap_or(p.semantic.success),
        ),
        (
            "warning",
            ov.and_then(|o| o.warning).unwrap_or(p.semantic.warning),
        ),
        (
            "error",
            ov.and_then(|o| o.error).unwrap_or(p.semantic.error),
        ),
    ] {
        insert_color(&mut colors, key, color);
    }

    // The 13 fixed syntax hues.
    let mut syntax: Map<String, Value> = Map::new();
    for (key, color) in [
        ("blue", ov.and_then(|o| o.syntax_blue).unwrap_or(s.function)),
        (
            "flamingo",
            ov.and_then(|o| o.syntax_flamingo).unwrap_or(s.string),
        ),
        ("green", ov.and_then(|o| o.syntax_green).unwrap_or(s.number)),
        (
            "mauve",
            ov.and_then(|o| o.syntax_mauve).unwrap_or(s.keyword),
        ),
        (
            "overlay2",
            ov.and_then(|o| o.syntax_overlay2).unwrap_or(p.text.muted),
        ),
        (
            "peach",
            ov.and_then(|o| o.syntax_peach).unwrap_or(s.parameter),
        ),
        ("pink", ov.and_then(|o| o.syntax_pink).unwrap_or(s.operator)),
        ("red", ov.and_then(|o| o.syntax_red).unwrap_or(s.invalid)),
        (
            "sapphire",
            ov.and_then(|o| o.syntax_sapphire).unwrap_or(s.type_),
        ),
        (
            "subtext0",
            ov.and_then(|o| o.syntax_subtext0)
                .unwrap_or(p.text.secondary),
        ),
        ("teal", ov.and_then(|o| o.syntax_teal).unwrap_or(s.escape)),
        (
            "text",
            ov.and_then(|o| o.syntax_text).unwrap_or(p.text.primary),
        ),
        (
            "yellow",
            ov.and_then(|o| o.syntax_yellow).unwrap_or(s.constant),
        ),
    ] {
        insert_color(&mut syntax, key, color);
    }

    let description = ov
        .and_then(|o| o.description.clone())
        .unwrap_or_else(|| format!("Kiseki {}", theme.name));

    let mut doc: Map<String, Value> = Map::new();
    doc.insert("name".to_string(), json!(THEME_ID));
    doc.insert("appearance".to_string(), json!(theme.appearance.as_str()));
    doc.insert("label".to_string(), json!("Kiseki"));
    doc.insert(
        "description".to_string(),
        json!(clamp_chars(&description, 120)),
    );
    doc.insert("colors".to_string(), Value::Object(colors));
    doc.insert("syntax".to_string(), Value::Object(syntax));
    let mut doc = Value::Object(doc);

    merge_passthrough(&mut doc, passthrough_for(theme, "minimax-code"));
    pretty_theme_json(&doc)
}
