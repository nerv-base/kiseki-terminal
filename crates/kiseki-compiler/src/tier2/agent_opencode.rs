//! OpenCode theme artefact (`~/.config/opencode/themes/kiseki.json`).
//!
//! Shape: `{"$schema": ..., "defs": {}, "theme": {...}}`. The loader only
//! requires `theme` to be a non-array object.
//!
//! Verified against the installed OpenCode 1.19.6 binary:
//!
//! * 52 known keys exist — 49 colour keys plus `selectedListItemText`
//!   (defaults to `background`), `backgroundMenu` (defaults to
//!   `backgroundElement`) and `thinkingOpacity` (a number, default `0.6`).
//! * There is no key whitelist: unknown keys are parsed as extra colours and
//!   kept, missing keys are simply missing.
//! * Accepted values are `"transparent"` / `"none"` (identical, alpha 0), any
//!   `#`-prefixed hex string, a bare name resolved against `defs` then against
//!   the theme's own keys, a JSON number (xterm/ANSI-256 index) and a per-key
//!   `{"dark": ..., "light": ...}` object. oklch/okhsl, CSS colour names, an
//!   ANSI index written as a string and `$`-prefixed references are *not*
//!   accepted.
//! * A malformed colour reference throws, and an unparseable JSON file in any
//!   scanned themes directory silently resets the active theme to `opencode`.
//!
//! Therefore this compiler emits only `#RRGGBB` hex strings and the literal
//! `"none"`: no `defs` indirection, no ANSI numbers, no per-key dark/light
//! objects, and `defs` stays an empty object.

use kiseki_schema::ResolvedTheme;
use kiseki_types::Color;
use serde_json::{Map, Value};

use super::merge_passthrough;

/// `$schema` URL written into every artefact.
const SCHEMA_URL: &str = "https://opencode.ai/theme.json";

/// The literal OpenCode reads as fully transparent (alpha 0). `"transparent"`
/// behaves identically; `"none"` is the shorter spelling and is what this
/// compiler emits.
const NONE: &str = "none";

/// Emission order of the top-level keys.
const TOP_LEVEL_KEYS: &[&str] = &["$schema", "defs", "theme"];

/// Emission order of the `theme` keys: the 52 keys OpenCode 1.19.6 knows
/// about. `thinkingOpacity` is emitted last and only when the theme overrides
/// it (the host default is `0.6`).
const THEME_KEYS: &[&str] = &[
    "primary",
    "secondary",
    "accent",
    "error",
    "warning",
    "success",
    "info",
    "text",
    "textMuted",
    "background",
    "backgroundPanel",
    "backgroundElement",
    "border",
    "borderActive",
    "borderSubtle",
    "diffAdded",
    "diffRemoved",
    "diffContext",
    "diffHunkHeader",
    "diffHighlightAdded",
    "diffHighlightRemoved",
    "diffAddedBg",
    "diffRemovedBg",
    "diffContextBg",
    "diffLineNumber",
    "diffAddedLineNumberBg",
    "diffRemovedLineNumberBg",
    "markdownText",
    "markdownHeading",
    "markdownLink",
    "markdownLinkText",
    "markdownCode",
    "markdownBlockQuote",
    "markdownEmph",
    "markdownStrong",
    "markdownHorizontalRule",
    "markdownListItem",
    "markdownListEnumeration",
    "markdownImage",
    "markdownImageText",
    "markdownCodeBlock",
    "syntaxComment",
    "syntaxKeyword",
    "syntaxFunction",
    "syntaxVariable",
    "syntaxString",
    "syntaxNumber",
    "syntaxType",
    "syntaxOperator",
    "syntaxPunctuation",
    "selectedListItemText",
    "backgroundMenu",
];

/// Renders `generated/agents/opencode.json`.
pub fn render_opencode(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let m = &theme.markdown;
    let u = &theme.ui;
    let o = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.opencode.as_ref());
    let transparent = theme.effective_agent_surface.is_transparent();

    let hex = |color: Color| Value::String(color.to_hex());
    let none = || Value::String(NONE.to_string());
    // Canvas keys collapse to `"none"` in transparent mode so the terminal
    // background (wallpaper / shader) shows through.
    let surface = |color: Color| {
        if transparent {
            none()
        } else {
            hex(color)
        }
    };

    let border_subtle = o
        .and_then(|opencode| opencode.border_subtle)
        .unwrap_or(p.surfaces.overlay0);
    let added_line_number_bg = o
        .and_then(|opencode| opencode.diff_added_line_number_bg)
        .unwrap_or(d.add_bg);
    let removed_line_number_bg = o
        .and_then(|opencode| opencode.diff_removed_line_number_bg)
        .unwrap_or(d.delete_bg);
    // Always emitted explicitly: with a transparent `background` OpenCode
    // would otherwise derive it from the luminance of `primary`, which is
    // rarely what an author wants.
    let selected_list_item_text = o
        .and_then(|opencode| opencode.selected_list_item_text)
        .unwrap_or(p.text.primary);
    let background_menu_override = o.and_then(|opencode| opencode.background_menu);

    let mut entries: Vec<(&'static str, Value)> = Vec::with_capacity(THEME_KEYS.len() + 1);
    entries.push(("primary", hex(p.accents.primary)));
    entries.push(("secondary", hex(p.accents.secondary)));
    entries.push(("accent", hex(p.accents.tertiary)));
    entries.push(("error", hex(p.semantic.error)));
    entries.push(("warning", hex(p.semantic.warning)));
    entries.push(("success", hex(p.semantic.success)));
    entries.push(("info", hex(p.semantic.info)));
    entries.push(("text", hex(p.text.primary)));
    entries.push(("textMuted", hex(p.text.muted)));
    entries.push(("background", surface(p.surfaces.base)));
    entries.push(("backgroundPanel", surface(p.surfaces.mantle)));
    entries.push(("backgroundElement", surface(p.surfaces.surface0)));
    entries.push(("border", hex(u.border)));
    entries.push(("borderActive", hex(u.border_focused)));
    entries.push(("borderSubtle", hex(border_subtle)));
    entries.push(("diffAdded", hex(d.add_fg)));
    entries.push(("diffRemoved", hex(d.delete_fg)));
    entries.push(("diffContext", hex(d.context_fg)));
    entries.push(("diffHunkHeader", hex(d.hunk_header_fg)));
    entries.push(("diffHighlightAdded", hex(d.inline_add_bg)));
    entries.push(("diffHighlightRemoved", hex(d.inline_delete_bg)));
    entries.push(("diffAddedBg", surface(d.add_bg)));
    entries.push(("diffRemovedBg", surface(d.delete_bg)));
    entries.push(("diffContextBg", surface(p.surfaces.surface0)));
    entries.push(("diffLineNumber", hex(p.text.muted)));
    entries.push(("diffAddedLineNumberBg", surface(added_line_number_bg)));
    entries.push(("diffRemovedLineNumberBg", surface(removed_line_number_bg)));
    entries.push(("markdownText", hex(m.text)));
    entries.push(("markdownHeading", hex(m.heading)));
    entries.push(("markdownLink", hex(m.link)));
    entries.push(("markdownLinkText", hex(p.text.primary)));
    entries.push(("markdownCode", hex(m.code)));
    entries.push(("markdownBlockQuote", hex(m.blockquote)));
    entries.push(("markdownEmph", hex(m.emph)));
    entries.push(("markdownStrong", hex(m.strong)));
    entries.push(("markdownHorizontalRule", hex(m.hr)));
    entries.push(("markdownListItem", hex(p.text.primary)));
    entries.push(("markdownListEnumeration", hex(p.accents.secondary)));
    entries.push(("markdownImage", hex(m.link)));
    entries.push(("markdownImageText", hex(p.text.muted)));
    entries.push(("markdownCodeBlock", hex(m.code_block_bg)));
    entries.push(("syntaxComment", hex(s.comment)));
    entries.push(("syntaxKeyword", hex(s.keyword)));
    entries.push(("syntaxFunction", hex(s.function)));
    entries.push(("syntaxVariable", hex(s.variable)));
    entries.push(("syntaxString", hex(s.string)));
    entries.push(("syntaxNumber", hex(s.number)));
    entries.push(("syntaxType", hex(s.type_)));
    entries.push(("syntaxOperator", hex(s.operator)));
    entries.push(("syntaxPunctuation", hex(s.punctuation)));
    entries.push(("selectedListItemText", hex(selected_list_item_text)));
    // An explicit override survives transparent mode; otherwise the menu
    // disappears with the rest of the canvas.
    entries.push((
        "backgroundMenu",
        match background_menu_override {
            Some(color) => hex(color),
            None if transparent => none(),
            None => hex(p.surfaces.surface1),
        },
    ));

    // Numeric knob, not a colour: emitted only when the theme overrides it.
    if let Some(opacity) = o.and_then(|opencode| opencode.thinking_opacity) {
        if let Some(number) = serde_json::Number::from_f64(opacity) {
            entries.push(("thinkingOpacity", Value::Number(number)));
        }
    }

    let mut theme_map = Map::new();
    for (key, value) in entries {
        theme_map.insert(key.to_string(), value);
    }

    let mut doc = Value::Object(Map::from_iter([
        ("$schema".to_string(), Value::String(SCHEMA_URL.to_string())),
        ("defs".to_string(), Value::Object(Map::new())),
        ("theme".to_string(), Value::Object(theme_map)),
    ]));

    // Applied last: passthrough wins, and a `null` deletes a key.
    let passthrough = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.passthrough.as_ref())
        .and_then(|agents| agents.get("opencode"));
    merge_passthrough(&mut doc, passthrough);

    let mut out = String::with_capacity(2048);
    write_document(&mut out, &doc);
    out.push('\n');
    out
}

/// Serializes the merged document with the canonical key order.
///
/// `serde_json::Map` is a `BTreeMap` unless the `preserve_order` feature is
/// enabled, so `serde_json::to_string_pretty` would alphabetize every key and
/// lose the documented order. The two ordered levels are therefore written
/// here, and every nested value is delegated to `serde_json` so the formatting
/// matches its pretty printer exactly.
fn write_document(out: &mut String, doc: &Value) {
    let Some(map) = doc.as_object() else {
        write_nested(out, doc, 0);
        return;
    };
    if map.is_empty() {
        out.push_str("{}");
        return;
    }

    let keys = ordered_keys(map, TOP_LEVEL_KEYS);
    out.push_str("{\n");
    for (index, key) in keys.iter().enumerate() {
        push_indent(out, 2);
        push_key(out, key);
        out.push_str(": ");
        let value = &map[key.as_str()];
        if key.as_str() == "theme" {
            match value.as_object() {
                Some(theme_map) => write_ordered_object(out, theme_map, THEME_KEYS, 2),
                None => write_nested(out, value, 2),
            }
        } else {
            write_nested(out, value, 2);
        }
        if index + 1 < keys.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push('}');
}

/// Writes one object with `order` first, then any remaining keys in the map's
/// own (deterministic) iteration order.
fn write_ordered_object(out: &mut String, map: &Map<String, Value>, order: &[&str], indent: usize) {
    if map.is_empty() {
        out.push_str("{}");
        return;
    }

    let keys = ordered_keys(map, order);
    out.push_str("{\n");
    for (index, key) in keys.iter().enumerate() {
        push_indent(out, indent + 2);
        push_key(out, key);
        out.push_str(": ");
        write_nested(out, &map[key.as_str()], indent + 2);
        if index + 1 < keys.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    push_indent(out, indent);
    out.push('}');
}

/// The keys of `map`, canonical ones first, in `order`.
fn ordered_keys<'a>(map: &'a Map<String, Value>, order: &[&str]) -> Vec<&'a String> {
    let mut keys: Vec<&String> = Vec::with_capacity(map.len());
    for wanted in order {
        if let Some((key, _)) = map.get_key_value(*wanted) {
            keys.push(key);
        }
    }
    for key in map.keys() {
        if !order.contains(&key.as_str()) {
            keys.push(key);
        }
    }
    keys
}

/// Writes a JSON string literal for an object key.
fn push_key(out: &mut String, key: &str) {
    match serde_json::to_string(key) {
        Ok(literal) => out.push_str(&literal),
        Err(_) => out.push_str("\"\""),
    }
}

/// Writes `value` with `serde_json`'s pretty printer, re-indenting every
/// continuation line to `indent` columns — byte-identical to what the pretty
/// printer itself produces at that nesting level.
fn write_nested(out: &mut String, value: &Value, indent: usize) {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_string());
    for (index, line) in pretty.lines().enumerate() {
        if index > 0 {
            out.push('\n');
            push_indent(out, indent);
        }
        out.push_str(line);
    }
}

fn push_indent(out: &mut String, columns: usize) {
    for _ in 0..columns {
        out.push(' ');
    }
}
