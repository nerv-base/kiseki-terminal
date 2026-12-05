//! Claude Code theme artefact (`~/.claude/themes/kiseki.json`).
//!
//! Verified against the installed Claude Code 2.1.335 binary: the loader knows
//! exactly 72 override tokens, all six base presets define the same 72-key set,
//! and both unknown keys and values that fail the validator are dropped
//! silently. The validator accepts only `rgb(r,g,b)`, `#rrggbb`, `#rgb`,
//! `ansi256(N)` and `ansi:<name>` — there is no alpha channel at all, and
//! `secondaryText` / `thinking` do not exist in the host. Every value emitted
//! here is therefore a 6-digit `#rrggbb` string.

use kiseki_schema::ResolvedTheme;
use kiseki_types::{Appearance, Color};

use super::merge_passthrough;

/// How far a shimmer token is lightened toward white.
const SHIMMER_MIX: f64 = 0.35;
/// How far `subtle` is pulled toward the canvas so it reads as a quieter tier
/// than `inactive`.
const SUBTLE_MIX: f64 = 0.45;
/// How far the user-message hover state is pulled toward the primary text color.
const HOVER_MIX: f64 = 0.12;

/// Top-level key order of the emitted document.
const TOP_LEVEL_ORDER: &[&str] = &["name", "base", "overrides"];

/// Renders `generated/agents/claude-code.json`.
///
/// In transparent surface mode the only mechanism the host offers is the ANSI
/// base preset (`dark-ansi` / `light-ansi`, which resolves every token except
/// `professionalBlue` to `ansi:<name>`); the 41 override tokens are still
/// emitted with real `#rrggbb` values because all six presets define all 72
/// keys, so nothing is dropped.
pub fn render_claude_code(theme: &ResolvedTheme) -> String {
    let ov = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.claude_code.as_ref());
    let p = &theme.palette;
    let d = &theme.diff;
    let a = &theme.agent;
    let u = &theme.ui;

    let base = match ov.and_then(|o| o.base) {
        Some(base) => base.as_str(),
        None => match (
            theme.appearance,
            theme.effective_agent_surface.is_transparent(),
        ) {
            (Appearance::Dark, false) => "dark",
            (Appearance::Light, false) => "light",
            (Appearance::Dark, true) => "dark-ansi",
            (Appearance::Light, true) => "light-ansi",
        },
    };

    // Tokens the shimmer / hover derivations read back after their own
    // override has been applied, so an author override propagates to both.
    let claude = ov.and_then(|o| o.claude).unwrap_or(a.assistant_accent);
    let inactive = ov.and_then(|o| o.inactive).unwrap_or(p.text.muted);
    let permission = ov.and_then(|o| o.permission).unwrap_or(a.permission_accent);
    let prompt_border = ov.and_then(|o| o.prompt_border).unwrap_or(a.prompt_border);
    let fast_mode = ov.and_then(|o| o.fast_mode).unwrap_or(p.accents.primary);
    let warning = ov.and_then(|o| o.warning).unwrap_or(p.semantic.warning);
    let user_message_bg = ov
        .and_then(|o| o.user_message_background)
        .unwrap_or(a.user_message_bg);

    // The 41 emitted override tokens, in emission order.
    let tokens: [(&'static str, Color); 41] = [
        ("claude", claude),
        (
            "claudeShimmer",
            ov.and_then(|o| o.claude_shimmer)
                .unwrap_or_else(|| shimmer(claude)),
        ),
        ("text", ov.and_then(|o| o.text).unwrap_or(p.text.primary)),
        (
            "inverseText",
            ov.and_then(|o| o.inverse_text).unwrap_or(p.text.inverse),
        ),
        ("inactive", inactive),
        (
            "inactiveShimmer",
            ov.and_then(|o| o.inactive_shimmer)
                .unwrap_or_else(|| shimmer(inactive)),
        ),
        (
            "subtle",
            ov.and_then(|o| o.subtle)
                .unwrap_or_else(|| p.text.muted.mix_oklch(p.surfaces.base, SUBTLE_MIX)),
        ),
        (
            "suggestion",
            ov.and_then(|o| o.suggestion).unwrap_or(p.semantic.info),
        ),
        (
            "remember",
            ov.and_then(|o| o.remember).unwrap_or(p.semantic.info),
        ),
        ("permission", permission),
        (
            "permissionShimmer",
            ov.and_then(|o| o.permission_shimmer)
                .unwrap_or_else(|| shimmer(permission)),
        ),
        ("promptBorder", prompt_border),
        (
            "promptBorderShimmer",
            ov.and_then(|o| o.prompt_border_shimmer)
                .unwrap_or_else(|| shimmer(prompt_border)),
        ),
        (
            "bashBorder",
            ov.and_then(|o| o.bash_border).unwrap_or(a.shell_border),
        ),
        (
            "planMode",
            ov.and_then(|o| o.plan_mode).unwrap_or(p.accents.secondary),
        ),
        (
            "autoAccept",
            ov.and_then(|o| o.auto_accept).unwrap_or(p.semantic.success),
        ),
        ("ide", ov.and_then(|o| o.ide).unwrap_or(p.accents.tertiary)),
        ("fastMode", fast_mode),
        (
            "fastModeShimmer",
            ov.and_then(|o| o.fast_mode_shimmer)
                .unwrap_or_else(|| shimmer(fast_mode)),
        ),
        (
            "effortUltra",
            ov.and_then(|o| o.effort_ultra).unwrap_or(p.semantic.error),
        ),
        (
            "success",
            ov.and_then(|o| o.success).unwrap_or(p.semantic.success),
        ),
        (
            "error",
            ov.and_then(|o| o.error).unwrap_or(p.semantic.error),
        ),
        ("warning", warning),
        (
            "warningShimmer",
            ov.and_then(|o| o.warning_shimmer)
                .unwrap_or_else(|| shimmer(warning)),
        ),
        (
            "merged",
            ov.and_then(|o| o.merged).unwrap_or(p.accents.tertiary),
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
            "diffAddedDimmed",
            ov.and_then(|o| o.diff_added_dimmed).unwrap_or(d.add_bg),
        ),
        (
            "diffRemovedDimmed",
            ov.and_then(|o| o.diff_removed_dimmed)
                .unwrap_or(d.delete_bg),
        ),
        (
            "diffAddedWord",
            ov.and_then(|o| o.diff_added_word)
                .unwrap_or(d.inline_add_bg),
        ),
        (
            "diffRemovedWord",
            ov.and_then(|o| o.diff_removed_word)
                .unwrap_or(d.inline_delete_bg),
        ),
        ("userMessageBackground", user_message_bg),
        (
            "userMessageBackgroundHover",
            ov.and_then(|o| o.user_message_background_hover)
                .unwrap_or_else(|| user_message_bg.mix_oklch(p.text.primary, HOVER_MIX)),
        ),
        (
            "bashMessageBackgroundColor",
            ov.and_then(|o| o.bash_message_background_color)
                .unwrap_or(p.surfaces.surface0),
        ),
        (
            "memoryBackgroundColor",
            ov.and_then(|o| o.memory_background_color)
                .unwrap_or(p.surfaces.surface1),
        ),
        (
            "selectionBg",
            ov.and_then(|o| o.selection_bg)
                .unwrap_or(p.interaction.selection_bg),
        ),
        (
            "composerSidebarBackground",
            ov.and_then(|o| o.composer_sidebar_background)
                .unwrap_or(u.panel_bg),
        ),
        (
            "rate_limit_fill",
            ov.and_then(|o| o.rate_limit_fill)
                .unwrap_or(p.accents.primary),
        ),
        (
            "rate_limit_empty",
            ov.and_then(|o| o.rate_limit_empty)
                .unwrap_or(p.surfaces.surface1),
        ),
        (
            "briefLabelYou",
            ov.and_then(|o| o.brief_label_you)
                .unwrap_or(p.accents.primary),
        ),
        (
            "briefLabelClaude",
            ov.and_then(|o| o.brief_label_claude)
                .unwrap_or(a.assistant_accent),
        ),
    ];

    let mut overrides = serde_json::Map::with_capacity(tokens.len());
    let mut override_order: Vec<&'static str> = Vec::with_capacity(tokens.len());
    for (key, color) in tokens {
        overrides.insert(key.to_string(), serde_json::Value::String(color.to_hex()));
        override_order.push(key);
    }

    let mut doc = serde_json::Value::Object(serde_json::Map::with_capacity(3));
    if let Some(object) = doc.as_object_mut() {
        object.insert(
            "name".to_string(),
            serde_json::Value::String(format!("Kiseki ({})", theme.name)),
        );
        object.insert("base".to_string(), serde_json::Value::String(base.into()));
        object.insert(
            "overrides".to_string(),
            serde_json::Value::Object(overrides),
        );
    }

    // Passthrough is the escape hatch and always wins; it is applied last.
    let passthrough = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.passthrough.as_ref())
        .and_then(|map| map.get("claude-code"));
    merge_passthrough(&mut doc, passthrough);

    render_document(&doc, &override_order)
}

/// Lightens `color` toward white, the shape Claude Code's shimmer tokens take
/// relative to their base token.
fn shimmer(color: Color) -> Color {
    color.mix_oklch(Color::WHITE, SHIMMER_MIX)
}

/// Serializes the merged document, keeping `order` first and every remaining
/// key (passthrough additions) in the map's own sorted order.
///
/// `serde_json::Map` is a `BTreeMap` in this workspace (`preserve_order` is not
/// enabled), so the shared `pretty_theme_json` would reorder the override keys
/// alphabetically; this writer preserves the documented emission order while
/// staying byte-for-byte deterministic.
fn render_document(doc: &serde_json::Value, override_order: &[&str]) -> String {
    let Some(object) = doc.as_object() else {
        return super::pretty_theme_json(doc);
    };

    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    let keys = ordered_keys(object, TOP_LEVEL_ORDER);
    let last = keys.len().saturating_sub(1);
    for (index, key) in keys.iter().enumerate() {
        let order: &[&str] = if key.as_str() == "overrides" {
            override_order
        } else {
            &[]
        };
        write_entry(&mut out, key, &object[*key], order, 1, index != last);
    }
    out.push_str("}\n");
    out
}

/// Writes one `"key": value` entry at `depth`, recursing into objects so a
/// nested object can honour its own key order.
fn write_entry(
    out: &mut String,
    key: &str,
    value: &serde_json::Value,
    order: &[&str],
    depth: usize,
    comma: bool,
) {
    out.push_str(&indent(depth));
    out.push_str(&serde_json::Value::String(key.to_string()).to_string());
    out.push_str(": ");
    match value {
        serde_json::Value::Object(map) if !map.is_empty() => {
            out.push_str("{\n");
            let keys = ordered_keys(map, order);
            let last = keys.len().saturating_sub(1);
            for (index, child) in keys.iter().enumerate() {
                write_entry(out, child, &map[*child], &[], depth + 1, index != last);
            }
            out.push_str(&indent(depth));
            out.push('}');
        }
        other => {
            let pad = indent(depth);
            for (index, line) in format!("{other:#}").lines().enumerate() {
                if index > 0 {
                    out.push('\n');
                    out.push_str(&pad);
                }
                out.push_str(line);
            }
        }
    }
    if comma {
        out.push(',');
    }
    out.push('\n');
}

/// Every key of `map`, ordered keys first (in `order`), then the rest in the
/// map's own deterministic order.
fn ordered_keys<'a>(
    map: &'a serde_json::Map<String, serde_json::Value>,
    order: &[&str],
) -> Vec<&'a String> {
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

fn indent(depth: usize) -> String {
    "  ".repeat(depth)
}
