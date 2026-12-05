//! OpenAI Codex CLI theme artefact (`$CODEX_HOME/themes/kiseki.tmTheme`).
//!
//! Codex loads the file through syntect and only ever *queries* a fixed set of
//! TextMate scopes, so any other scope in the document is inert and produces no
//! warning. Verified against the shipped `codex` 0.173.0 binary:
//!
//! * `codex.accent` is the only Codex-specific scope — `codex.secondary`,
//!   `codex.info`, `codex.success`, `codex.warning`, `codex.danger`,
//!   `token.*-token`, `markup.inserted.diff`, `markup.deleted.diff`,
//!   `markup.changed.diff` and `line_highlight` do not exist and are never
//!   emitted.
//! * The global `settings.background` is never read (all six built-in model
//!   themes omit it), which is precisely how the terminal background stays
//!   visible — see [`render_codex_tmtheme`].
//! * Diff row backgrounds come from the *background* of `markup.inserted` /
//!   `markup.deleted`.
//! * The ten `status-*` scopes are resolved by Codex from the syntax scopes, so
//!   theming the status line means emitting good syntax scopes — no `status-*`
//!   rule is written.
//!
//! Values are `#rrggbb` or `#rrggbbaa`; alpha is honoured by syntect, which is
//! how the built-in Dali/Davinci themes express "draw nothing" (`#00000001`).
//! No ANSI indices, no `none`/`transparent`, no oklch.

use kiseki_schema::ResolvedTheme;
use kiseki_types::Color;

use super::{render_tmtheme_document, tmtheme_global_settings, tmtheme_syntax_rules, TmThemeRule};

/// Global `settings` keys a passthrough document may set or remove.
const SETTINGS_KEYS: [&str; 7] = [
    "foreground",
    "caret",
    "selection",
    "selectionForeground",
    "lineHighlight",
    "gutterForeground",
    "background",
];

/// The `fontStyle` values syntect understands.
const FONT_STYLES: [&str; 7] = [
    "bold",
    "italic",
    "underline",
    "bold italic",
    "bold underline",
    "italic underline",
    "bold italic underline",
];

/// A rule whose name and scope are owned.
///
/// Passthrough scopes arrive as JSON object keys, so they cannot be borrowed
/// from a `'static` literal like the shared syntax rules; the owned form lets
/// them be merged before the borrowed [`TmThemeRule`] view is handed to the
/// shared plist writer.
struct OwnedRule {
    name: String,
    scope: String,
    foreground: Option<String>,
    background: Option<String>,
    font_style: Option<String>,
}

impl OwnedRule {
    fn new(
        name: &str,
        scope: &str,
        foreground: Color,
        background: Option<Color>,
        font_style: Option<&str>,
    ) -> Self {
        Self {
            name: name.to_string(),
            scope: scope.to_string(),
            foreground: Some(foreground.to_hex()),
            background: background.map(Color::to_hex),
            font_style: font_style.map(str::to_string),
        }
    }
}

/// Renders the Codex theme artefact installed as `$CODEX_HOME/themes/kiseki.tmTheme`.
///
/// A file whose extension is not exactly `tmTheme`, or that syntect fails to
/// parse, is silently excluded and Codex falls back to its default theme — so
/// every passthrough value is validated before it is written.
pub fn render_codex_tmtheme(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let d = &theme.diff;
    let m = &theme.markdown;
    let codex = theme.overrides.as_ref().and_then(|o| o.codex.as_ref());

    // Nothing in the binary reads `settings.background` and the six built-in
    // model themes omit it entirely, so it is never written: that is how the
    // terminal background stays visible. The artefact is therefore identical
    // for solid and transparent agent-surface modes and deliberately never
    // branches on `theme.effective_agent_surface`.
    let mut global = tmtheme_global_settings(theme, false);

    // Shared syntax scopes, minus the two diff scopes re-emitted below with row
    // backgrounds. `markup.changed` is kept: Codex does not read it, but it is
    // harmless and keeps the artefact useful in other TextMate hosts.
    let mut rules: Vec<OwnedRule> = tmtheme_syntax_rules(theme)
        .into_iter()
        .filter(|rule| !matches!(rule.scope, "markup.inserted" | "markup.deleted"))
        .map(|rule| OwnedRule {
            name: rule.name.to_string(),
            scope: rule.scope.to_string(),
            foreground: rule.foreground,
            background: rule.background,
            font_style: rule.font_style.map(str::to_string),
        })
        .collect();

    let accent = codex.and_then(|c| c.accent).unwrap_or(p.accents.primary);
    let inserted_bg = codex.and_then(|c| c.diff_inserted_bg).unwrap_or(d.add_bg);
    let deleted_bg = codex.and_then(|c| c.diff_deleted_bg).unwrap_or(d.delete_bg);
    let inline_code_bg = codex
        .and_then(|c| c.inline_code_bg)
        .unwrap_or(m.code_block_bg);
    let heading = codex.and_then(|c| c.markdown_heading).unwrap_or(m.heading);
    let emphasis = codex.and_then(|c| c.markdown_emphasis).unwrap_or(m.emph);
    let strong = codex.and_then(|c| c.markdown_strong).unwrap_or(m.strong);
    let list_marker = codex
        .and_then(|c| c.markdown_list_marker)
        .unwrap_or(p.accents.secondary);
    let link = codex.and_then(|c| c.markdown_link).unwrap_or(m.link);
    let blockquote = codex
        .and_then(|c| c.markdown_blockquote)
        .unwrap_or(m.blockquote);

    // The only Codex-specific scope.
    rules.push(OwnedRule::new(
        "Codex Accent",
        "codex.accent",
        accent,
        None,
        None,
    ));

    // Diff rows: Codex paints the whole row from the *background* of these
    // scopes, so the theme's diff surfaces are emitted here rather than as a
    // global setting. `diff.inserted` / `diff.deleted` mirror them.
    rules.push(OwnedRule::new(
        "Diff Inserted",
        "markup.inserted",
        d.add_fg,
        Some(inserted_bg),
        None,
    ));
    rules.push(OwnedRule::new(
        "Diff Inserted (diff scope)",
        "diff.inserted",
        d.add_fg,
        Some(inserted_bg),
        None,
    ));
    rules.push(OwnedRule::new(
        "Diff Deleted",
        "markup.deleted",
        d.delete_fg,
        Some(deleted_bg),
        None,
    ));
    rules.push(OwnedRule::new(
        "Diff Deleted (diff scope)",
        "diff.deleted",
        d.delete_fg,
        Some(deleted_bg),
        None,
    ));

    // Inline code. `settings.line_highlight` is never read, so the inline-code
    // background rides on the two inline-code markdown scopes instead.
    rules.push(OwnedRule::new(
        "Markdown Inline Code",
        "markup.inline.raw.string.markdown",
        m.code,
        Some(inline_code_bg),
        None,
    ));
    rules.push(OwnedRule::new(
        "Markdown Inline Code (raw)",
        "markup.raw.inline.markdown",
        m.code,
        Some(inline_code_bg),
        None,
    ));

    // Headings: the generic selector plus the six level selectors Codex queries.
    rules.push(OwnedRule::new(
        "Markdown Heading",
        "markup.heading.markdown",
        heading,
        None,
        None,
    ));
    for level in 1..=6 {
        rules.push(OwnedRule {
            name: format!("Markdown Heading {level}"),
            scope: format!("markup.heading.{level}.markdown"),
            foreground: Some(heading.to_hex()),
            background: None,
            font_style: Some("bold".to_string()),
        });
    }

    // Codex's statusline resolves each `Color` role through a fixed list of
    // TextMate selectors, and a selector only matches a scope that is equal to
    // or *below* it — so `markup.heading.markdown` never matches a bare
    // `markup.heading` token. The statusline chains that start with an
    // un-themed selector therefore fall through to the global foreground:
    //
    // * `status-thread` = `markup.heading` / `entity.name.section`
    // * `status-path`   = `string` / `markup.underline.link`
    // * `status-usage`  = `constant.numeric` / `constant`
    //
    // The last two already have a themed first choice, but the bare selectors are
    // emitted anyway so a role whose first selector misses still gets a colour.
    rules.push(OwnedRule::new(
        "Statusline Heading",
        "markup.heading, entity.name.section",
        heading,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Statusline Link",
        "markup.underline.link",
        link,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Statusline Constant",
        "constant",
        theme.syntax.constant,
        None,
        None,
    ));

    rules.push(OwnedRule::new(
        "Markdown Emphasis",
        "markup.italic.markdown",
        emphasis,
        None,
        Some("italic"),
    ));
    rules.push(OwnedRule::new(
        "Markdown Strong",
        "markup.bold.markdown",
        strong,
        None,
        Some("bold"),
    ));
    rules.push(OwnedRule::new(
        "Markdown List Numbered",
        "markup.list.numbered.markdown",
        list_marker,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Markdown List Unnumbered",
        "markup.list.unnumbered.markdown",
        list_marker,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Markdown List Bullet",
        "markup.list.bullet.markdown",
        list_marker,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Markdown Link",
        "markup.underline.link.markdown",
        link,
        None,
        None,
    ));
    rules.push(OwnedRule::new(
        "Markdown Quote",
        "markup.quote.markdown",
        blockquote,
        None,
        None,
    ));

    // Markdown table headers and Mermaid nodes/edges deliberately get no rule:
    // Codex resolves them from `entity.name.type` / `support.type` / `variable`
    // (and Mermaid edges from `comment`), which are exactly the syntax scopes
    // above, so they cannot be themed independently of the code colours.

    // Passthrough is applied last so it wins over the typed overrides.
    if let Some(document) = theme
        .overrides
        .as_ref()
        .and_then(|o| o.passthrough.as_ref())
        .and_then(|map| map.get("codex"))
        .and_then(serde_json::Value::as_object)
    {
        for (key, value) in document {
            if key == "settings" {
                apply_passthrough_settings(&mut global, value);
            } else {
                apply_passthrough_scope(&mut rules, key, value);
            }
        }
    }

    let name = format!("Kiseki ({})", theme.name);
    let borrowed: Vec<TmThemeRule<'_>> = rules
        .iter()
        .map(|rule| TmThemeRule {
            name: &rule.name,
            scope: &rule.scope,
            foreground: rule.foreground.clone(),
            background: rule.background.clone(),
            font_style: rule.font_style.as_deref(),
        })
        .collect();

    render_tmtheme_document(&name, &global, &borrowed)
}

/// Applies one passthrough scope entry.
///
/// A JSON `null` removes the rule with that exact scope; an object replaces an
/// existing rule with that exact scope string, or is appended otherwise. Any
/// key that fails validation is skipped entirely.
fn apply_passthrough_scope(rules: &mut Vec<OwnedRule>, scope: &str, value: &serde_json::Value) {
    if value.is_null() {
        rules.retain(|rule| rule.scope != scope);
        return;
    }

    // Never emit a file syntect cannot parse: a scope key that could not be a
    // selector, or one carrying characters XML 1.0 forbids, skips the entry.
    if !is_usable_scope(scope) {
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };

    let mut foreground = None;
    let mut background = None;
    let mut font_style = None;
    for (key, raw) in object {
        match key.as_str() {
            "foreground" | "background" => {
                let Some(color) = validated_color(raw) else {
                    return;
                };
                if key == "foreground" {
                    foreground = Some(color);
                } else {
                    background = Some(color);
                }
            }
            "fontStyle" => {
                let Some(style) = raw.as_str().filter(|style| FONT_STYLES.contains(style)) else {
                    return;
                };
                font_style = Some(style.to_string());
            }
            // An inner key we cannot write is a validation failure, not a
            // silent no-op.
            _ => return,
        }
    }

    let replacement = OwnedRule {
        name: scope.to_string(),
        scope: scope.to_string(),
        foreground,
        background,
        font_style,
    };
    if let Some(existing) = rules.iter_mut().find(|rule| rule.scope == scope) {
        *existing = replacement;
    } else {
        rules.push(replacement);
    }
}

/// Merges the passthrough `settings` object into the global settings.
///
/// Only whitelisted key names are accepted; a `null` value removes the key and
/// a non-colour value is skipped. A `null` (or any non-object) for the
/// `settings` key itself is a no-op — the global settings dictionary is
/// mandatory and always carries the theme's own foreground.
fn apply_passthrough_settings(global: &mut Vec<(&'static str, String)>, value: &serde_json::Value) {
    let Some(object) = value.as_object() else {
        return;
    };

    for (key, raw) in object {
        let Some(name) = SETTINGS_KEYS
            .iter()
            .copied()
            .find(|accepted| *accepted == key.as_str())
        else {
            continue;
        };

        if raw.is_null() {
            global.retain(|(existing, _)| *existing != name);
            continue;
        }
        let Some(color) = validated_color(raw) else {
            continue;
        };
        if let Some(slot) = global.iter_mut().find(|(existing, _)| *existing == name) {
            slot.1 = color;
        } else {
            global.push((name, color));
        }
    }
}

/// Returns the value verbatim when it is a `#rgb` / `#rrggbb` / `#rrggbbaa`
/// colour string, otherwise `None`.
fn validated_color(value: &serde_json::Value) -> Option<String> {
    let raw = value.as_str()?;
    let digits = raw.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(raw.to_string())
}

/// Rejects scope keys that are blank or that carry characters XML 1.0 forbids
/// (which would make the whole plist unparseable and silently drop the theme).
fn is_usable_scope(scope: &str) -> bool {
    !scope.trim().is_empty()
        && scope.chars().all(|c| {
            matches!(c, '\t' | '\n' | '\r') || (c >= '\u{20}' && c != '\u{FFFE}' && c != '\u{FFFF}')
        })
}
