//! Gemini-shaped custom-theme artefacts: Gemini CLI, Qwen Code and Qoder CLI.
//!
//! All three hosts read a custom theme object of the same shape: a `name` plus
//! `type: "custom"`, a set of legacy FLAT keys and a nested `SemanticColors`
//! tree. Resolution inside each host is nested-first with a per-key flat
//! fallback, so every colour that exists in both forms is emitted twice — the
//! artefact then resolves identically no matter which loader path a given host
//! version takes.
//!
//! Transparency is deliberately *not* expressed here. `resolveColor("none")`
//! returns `undefined` in all three hosts, so a `"none"` value would silently
//! fall back to the built-in theme instead of going see-through. Solid colours
//! are therefore emitted for both `effective_agent_surface` modes, and making
//! the canvas see-through is left to the adapters (Gemini: `ui.useBackgroundColor
//! = false`; Qoder: it replaces `Background` with the real terminal background
//! itself).

use kiseki_schema::ResolvedTheme;
use kiseki_types::Color;

/// The canonical `#RRGGBB` form accepted by all three hosts.
fn hex(color: Color) -> String {
    color.to_hex()
}

/// Reads `overrides.passthrough.<agent>`, the raw escape hatch applied last.
fn passthrough<'a>(theme: &'a ResolvedTheme, agent: &str) -> Option<&'a serde_json::Value> {
    theme.overrides.as_ref()?.passthrough.as_ref()?.get(agent)
}

/// Applies the passthrough document (passthrough wins, `null` deletes) and
/// pretty-prints the result with exactly one trailing newline.
fn finish(mut doc: serde_json::Value, theme: &ResolvedTheme, agent: &str) -> String {
    super::merge_passthrough(&mut doc, passthrough(theme, agent));
    super::pretty_theme_json(&doc)
}

/// The banner gradient as a JSON array of hex strings, shared by the flat
/// `GradientColors` key and the nested `ui.gradient` leaf.
///
/// An authored *empty* array is treated as absent: the hosts index into the
/// gradient, so emitting `[]` would break the banner rather than dim it.
fn gradient(overridden: Option<&[Color]>, fallback: [Color; 3]) -> serde_json::Value {
    let colors: Vec<String> = match overridden {
        Some(colors) if !colors.is_empty() => colors.iter().copied().map(hex).collect(),
        _ => fallback.iter().copied().map(hex).collect(),
    };
    serde_json::json!(colors)
}

/// Qwen's dimmed warning/error variant: the accent pulled ~45% of the way
/// toward the canvas so a de-emphasised status line still reads as the same hue.
fn dim(color: Color, base: Color) -> Color {
    color.mix_oklch(base, 0.45)
}

/// Renders the Gemini CLI custom theme object (verified against 0.39.1).
///
/// Emitted key set:
///
/// - flat: `Background`, `Foreground`, `LightBlue`, `AccentBlue`, `AccentCyan`,
///   `AccentPurple`, `AccentGreen`, `AccentYellow`, `AccentRed`, `DiffAdded`,
///   `DiffRemoved`, `Comment`, `Gray`, `DarkGray`, `GradientColors`
/// - `text`: `primary`, `secondary`, `link`, `accent`, `response`
/// - `background`: `primary`, `diff.added`, `diff.removed`
/// - `ui`: `comment`, `symbol`, `active`, `focus`, `gradient`
/// - `status`: `error`, `success`, `warning`
///
/// Deliberately absent: nested `border` (0.39.1 ignores `border.default` and
/// reads only the flat `DarkGray`), `background.message`/`input`/`focus` (never
/// read), `ui.dark` (derived), `DiffModified` (unimplemented) and the flat
/// `InputBackground`/`MessageBackground`/`FocusBackground`/`FocusColor` (always
/// overwritten by the host).
pub fn render_gemini_cli(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let u = &theme.ui;
    let o = theme.overrides.as_ref().and_then(|ov| ov.gemini.as_ref());

    let gradient = gradient(
        o.and_then(|ov| ov.gradient.as_deref()),
        [p.accents.primary, p.accents.secondary, p.accents.tertiary],
    );
    // 0.39.1 reads the border only through the flat `DarkGray` key.
    let dark_gray = o.and_then(|ov| ov.border_default).unwrap_or(u.border);
    let response = o.and_then(|ov| ov.text_response).unwrap_or(p.text.primary);
    let symbol = o.and_then(|ov| ov.ui_symbol).unwrap_or(p.text.secondary);
    let active = o.and_then(|ov| ov.ui_active).unwrap_or(p.semantic.info);
    let focus = o.and_then(|ov| ov.ui_focus).unwrap_or(p.semantic.success);

    let doc = serde_json::json!({
        "name": "Kiseki",
        "type": "custom",
        "Background": hex(p.surfaces.base),
        "Foreground": hex(p.text.primary),
        "LightBlue": hex(p.semantic.info),
        "AccentBlue": hex(p.semantic.info),
        "AccentCyan": hex(p.semantic.info),
        "AccentPurple": hex(p.accents.tertiary),
        "AccentGreen": hex(p.semantic.success),
        "AccentYellow": hex(p.semantic.warning),
        "AccentRed": hex(p.semantic.error),
        "DiffAdded": hex(d.add_bg),
        "DiffRemoved": hex(d.delete_bg),
        "Comment": hex(s.comment),
        "Gray": hex(p.text.secondary),
        "DarkGray": hex(dark_gray),
        "GradientColors": gradient.clone(),
        "text": {
            "primary": hex(p.text.primary),
            "secondary": hex(p.text.secondary),
            "link": hex(p.semantic.info),
            "accent": hex(p.accents.tertiary),
            "response": hex(response),
        },
        "background": {
            "primary": hex(p.surfaces.base),
            "diff": {
                "added": hex(d.add_bg),
                "removed": hex(d.delete_bg),
            },
        },
        "ui": {
            "comment": hex(s.comment),
            "symbol": hex(symbol),
            "active": hex(active),
            "focus": hex(focus),
            "gradient": gradient,
        },
        "status": {
            "error": hex(p.semantic.error),
            "success": hex(p.semantic.success),
            "warning": hex(p.semantic.warning),
        },
    });

    finish(doc, theme, "gemini-cli")
}

/// Renders the Qwen Code custom theme object (verified against 0.29.3).
///
/// Emitted key set:
///
/// - flat: `Background`, `Foreground`, `LightBlue`, `AccentBlue`, `AccentCyan`,
///   `AccentPurple`, `AccentGreen`, `AccentYellow`, `AccentRed`,
///   `AccentYellowDim`, `AccentRedDim`, `Comment`, `Gray`, `DiffAdded`,
///   `DiffRemoved`, `GradientColors`
/// - `text`: `primary`, `secondary`, `link`, `accent`, `code`
/// - `background`: `primary`, `diff.added`, `diff.removed`
/// - `border`: `default`, `focused`
/// - `ui`: `comment`, `symbol`, `gradient`
/// - `status`: `error`, `success`, `warning`, `errorDim`, `warningDim`
///
/// Deliberately absent: `DiffModified` (documented but unimplemented),
/// `text.response`, `background.message`/`input`/`focus`, `ui.active`/`dark`/
/// `focus` and the flat `DarkGray` (Qwen derives it).
pub fn render_qwen_code(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let u = &theme.ui;
    let o = theme
        .overrides
        .as_ref()
        .and_then(|ov| ov.qwen_code.as_ref());

    let background = hex(o.and_then(|ov| ov.background).unwrap_or(p.surfaces.base));
    let foreground = hex(o.and_then(|ov| ov.foreground).unwrap_or(p.text.primary));
    let light_blue = hex(o.and_then(|ov| ov.light_blue).unwrap_or(p.semantic.info));
    let accent_blue = hex(o.and_then(|ov| ov.accent_blue).unwrap_or(p.semantic.info));
    let accent_cyan = hex(o.and_then(|ov| ov.accent_cyan).unwrap_or(p.semantic.info));
    let accent_purple = hex(o
        .and_then(|ov| ov.accent_purple)
        .unwrap_or(p.accents.tertiary));
    let accent_green = hex(o
        .and_then(|ov| ov.accent_green)
        .unwrap_or(p.semantic.success));
    let accent_yellow = hex(o
        .and_then(|ov| ov.accent_yellow)
        .unwrap_or(p.semantic.warning));
    let accent_red = hex(o.and_then(|ov| ov.accent_red).unwrap_or(p.semantic.error));
    let accent_yellow_dim = hex(o
        .and_then(|ov| ov.accent_yellow_dim)
        .unwrap_or_else(|| dim(p.semantic.warning, p.surfaces.base)));
    let accent_red_dim = hex(o
        .and_then(|ov| ov.accent_red_dim)
        .unwrap_or_else(|| dim(p.semantic.error, p.surfaces.base)));
    let comment = hex(o.and_then(|ov| ov.comment).unwrap_or(s.comment));
    let gray = hex(o.and_then(|ov| ov.gray).unwrap_or(p.text.secondary));
    let diff_added = hex(o.and_then(|ov| ov.diff_added).unwrap_or(d.add_bg));
    let diff_removed = hex(o.and_then(|ov| ov.diff_removed).unwrap_or(d.delete_bg));
    let text_code = hex(o.and_then(|ov| ov.text_code).unwrap_or(s.string));
    let border_default = hex(o.and_then(|ov| ov.border_default).unwrap_or(u.border));
    let border_focused = hex(o
        .and_then(|ov| ov.border_focused)
        .unwrap_or(u.border_focused));
    let symbol = hex(o.and_then(|ov| ov.ui_symbol).unwrap_or(p.text.secondary));
    let gradient = gradient(
        o.and_then(|ov| ov.gradient.as_deref()),
        [p.accents.primary, p.accents.secondary, p.accents.tertiary],
    );

    let doc = serde_json::json!({
        "name": "Kiseki",
        "type": "custom",
        "Background": background.clone(),
        "Foreground": foreground.clone(),
        "LightBlue": light_blue,
        "AccentBlue": accent_blue.clone(),
        "AccentCyan": accent_cyan,
        "AccentPurple": accent_purple.clone(),
        "AccentGreen": accent_green.clone(),
        "AccentYellow": accent_yellow.clone(),
        "AccentRed": accent_red.clone(),
        "AccentYellowDim": accent_yellow_dim.clone(),
        "AccentRedDim": accent_red_dim.clone(),
        "Comment": comment.clone(),
        "Gray": gray.clone(),
        "DiffAdded": diff_added.clone(),
        "DiffRemoved": diff_removed.clone(),
        "GradientColors": gradient.clone(),
        "text": {
            "primary": foreground,
            "secondary": gray,
            "link": accent_blue,
            "accent": accent_purple,
            "code": text_code,
        },
        "background": {
            "primary": background,
            "diff": {
                "added": diff_added,
                "removed": diff_removed,
            },
        },
        "border": {
            "default": border_default,
            "focused": border_focused,
        },
        "ui": {
            "comment": comment,
            "symbol": symbol,
            "gradient": gradient,
        },
        "status": {
            "error": accent_red,
            "success": accent_green,
            "warning": accent_yellow,
            "errorDim": accent_red_dim,
            "warningDim": accent_yellow_dim,
        },
    });

    finish(doc, theme, "qwen-code")
}

/// Renders the Qoder CLI custom theme object (verified against 1.1.105).
///
/// Emitted key set:
///
/// - flat: `Background`, `Foreground`, `LightBlue`, `AccentBlue`, `AccentCyan`,
///   `AccentPurple`, `AccentGreen`, `AccentYellow`, `AccentRed`, `Comment`,
///   `Gray`, `DarkGray`, `DiffAdded`, `DiffRemoved`, `GradientColors`
/// - `text`: `primary`, `secondary`, `link`, `accent`
/// - `background`: `primary`, `diff.added`, `diff.removed`
/// - `border`: `default`, `focused`
/// - `ui`: `comment`, `symbol`, `gradient`
/// - `status`: `error`, `success`, `warning`
///
/// Qoder's `CustomTheme` schema is `additionalProperties: false`, so nothing
/// else may appear: no `text.response`/`text.code`, no `status.errorDim`/
/// `warningDim`, no `AccentYellowDim`/`AccentRedDim`, no `ui.active`/`dark`/
/// `focus`.
pub fn render_qoder(theme: &ResolvedTheme) -> String {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let u = &theme.ui;
    let o = theme.overrides.as_ref().and_then(|ov| ov.qoder.as_ref());

    // Flat leaves first: every nested leaf below falls back to the *flat*
    // value, so an author pinning `gray` or `accentBlue` also moves
    // `text.secondary` / `text.link` unless they pin those too.
    let background = o.and_then(|ov| ov.background).unwrap_or(p.surfaces.base);
    let foreground = o.and_then(|ov| ov.foreground).unwrap_or(p.text.primary);
    let light_blue = o.and_then(|ov| ov.light_blue).unwrap_or(p.semantic.info);
    let accent_blue = o.and_then(|ov| ov.accent_blue).unwrap_or(p.semantic.info);
    let accent_cyan = o.and_then(|ov| ov.accent_cyan).unwrap_or(p.semantic.info);
    let accent_purple = o
        .and_then(|ov| ov.accent_purple)
        .unwrap_or(p.accents.tertiary);
    let accent_green = o
        .and_then(|ov| ov.accent_green)
        .unwrap_or(p.semantic.success);
    let accent_yellow = o
        .and_then(|ov| ov.accent_yellow)
        .unwrap_or(p.semantic.warning);
    let accent_red = o.and_then(|ov| ov.accent_red).unwrap_or(p.semantic.error);
    let comment = o.and_then(|ov| ov.comment).unwrap_or(s.comment);
    let gray = o.and_then(|ov| ov.gray).unwrap_or(p.text.secondary);
    let dark_gray = o.and_then(|ov| ov.dark_gray).unwrap_or(u.border);
    let diff_added = o.and_then(|ov| ov.diff_added).unwrap_or(d.add_bg);
    let diff_removed = o.and_then(|ov| ov.diff_removed).unwrap_or(d.delete_bg);

    let text_secondary = o.and_then(|ov| ov.text_secondary).unwrap_or(gray);
    let text_link = o.and_then(|ov| ov.text_link).unwrap_or(accent_blue);
    let text_accent = o.and_then(|ov| ov.text_accent).unwrap_or(accent_purple);
    let border_default = o.and_then(|ov| ov.border_default).unwrap_or(dark_gray);
    let border_focused = o
        .and_then(|ov| ov.border_focused)
        .unwrap_or(u.border_focused);
    let symbol = o.and_then(|ov| ov.ui_symbol).unwrap_or(p.text.secondary);
    let status_error = o.and_then(|ov| ov.status_error).unwrap_or(accent_red);
    let status_success = o.and_then(|ov| ov.status_success).unwrap_or(accent_green);
    let status_warning = o.and_then(|ov| ov.status_warning).unwrap_or(accent_yellow);
    let gradient = gradient(
        o.and_then(|ov| ov.gradient.as_deref()),
        [p.accents.primary, p.accents.secondary, p.accents.tertiary],
    );

    let doc = serde_json::json!({
        "type": "custom",
        "name": "Kiseki",
        "Background": hex(background),
        "Foreground": hex(foreground),
        "LightBlue": hex(light_blue),
        "AccentBlue": hex(accent_blue),
        "AccentCyan": hex(accent_cyan),
        "AccentPurple": hex(accent_purple),
        "AccentGreen": hex(accent_green),
        "AccentYellow": hex(accent_yellow),
        "AccentRed": hex(accent_red),
        "Comment": hex(comment),
        "Gray": hex(gray),
        "DarkGray": hex(dark_gray),
        "DiffAdded": hex(diff_added),
        "DiffRemoved": hex(diff_removed),
        "GradientColors": gradient.clone(),
        "text": {
            "primary": hex(foreground),
            "secondary": hex(text_secondary),
            "link": hex(text_link),
            "accent": hex(text_accent),
        },
        "background": {
            "primary": hex(background),
            "diff": {
                "added": hex(diff_added),
                "removed": hex(diff_removed),
            },
        },
        "border": {
            "default": hex(border_default),
            "focused": hex(border_focused),
        },
        "ui": {
            "comment": hex(comment),
            "symbol": hex(symbol),
            "gradient": gradient,
        },
        "status": {
            "error": hex(status_error),
            "success": hex(status_success),
            "warning": hex(status_warning),
        },
    });

    finish(doc, theme, "qoder")
}
