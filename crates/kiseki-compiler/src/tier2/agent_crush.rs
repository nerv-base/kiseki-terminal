//! Charm Crush theme artefact (`~/.config/crush/themes/kiseki.json`).
//!
//! Verified against Charm Crush v0.105.0 (binary inspection plus a real pty
//! run). The theme file struct is *only*
//!
//! ```text
//! ThemeFile { Base string `json:"base,omitempty"`; Palette }
//! ```
//!
//! so there is no `name`, no `type`, no `defs`, no `theme` wrapper and no
//! `$schema`: the theme name *is* the file name. Every other top-level key
//! makes Crush log `WARN Unknown field in theme file field=<key>`; the theme
//! still loads, but an unknown key means the file is not doing what it claims,
//! so this renderer emits none. The palette is 56 flat keys, all optional (an
//! absent value inherits from `base`); there is no `background`, no `border`,
//! no `text`/`textMuted`, no markdown/syntax keys and no line-number keys, and
//! diff is only insert/delete × fg/code_bg/gutter_bg.
//!
//! Validation is all-or-nothing: one bad value rejects the whole file with
//! `theme file kiseki.json: invalid palette colors: <key>: invalid color
//! "<value>"` and Crush silently falls back to `charmtone-panther`. A JSON type
//! mismatch is worse — `decode theme file: json: cannot unmarshal ...` fails
//! outright. Crush accepts 3/4/6/8-digit hex, an ANSI index as a *string*, or a
//! Charmtone colour name, but 4/8-digit hex may not render on the host theme
//! path, so this renderer emits only the safest subset: 6-digit `#rrggbb`
//! strings, always uppercase, always a JSON string.
//!
//! Transparency is **not** a palette value in Crush — it is the global
//! `options.tui.transparent` flag, which the adapter writes. This renderer
//! therefore always emits solid hex, in solid *and* transparent mode.

use kiseki_schema::{CrushOverrides, ResolvedTheme};
use kiseki_types::Color;

use super::merge_passthrough;

/// Theme Crush inherits from when the author pins none.
///
/// An empty or absent `base` resolves to `charmtone-panther` inside Crush; the
/// built-in themes are exactly `charmtone-panther`, `gruvbox-dark`, `keanu`,
/// `kitt`, `rose-pine`, `rose-pine-dawn` and `rose-pine-moon` (the old
/// `charmtone` alias no longer resolves).
const BASE_FALLBACK: &str = "charmtone-panther";

/// Renders `~/.config/crush/themes/kiseki.json` for `theme`.
///
/// The document is a single flat object: `base` first, then the 56 palette keys
/// in Crush's own declaration order. `overrides.crush.*` wins wherever it is
/// set, and `overrides.passthrough.crush` is merged last (a `null` there
/// deletes the key). Output is deterministic and ends with one newline.
pub fn render_crush(theme: &ResolvedTheme) -> String {
    let crush = theme.overrides.as_ref().and_then(|o| o.crush.as_ref());
    let passthrough = theme
        .overrides
        .as_ref()
        .and_then(|o| o.passthrough.as_ref())
        .and_then(|map| map.get("crush"));

    let entries = palette_entries(theme, crush);

    let mut doc = serde_json::Map::with_capacity(entries.len() + 1);
    doc.insert(
        "base".to_string(),
        serde_json::Value::String(base_theme(crush).to_string()),
    );
    for (key, color) in &entries {
        doc.insert(
            (*key).to_string(),
            serde_json::Value::String(color.to_hex()),
        );
    }

    let mut doc = serde_json::Value::Object(doc);
    merge_passthrough(&mut doc, passthrough);

    let mut order: Vec<&str> = Vec::with_capacity(entries.len() + 1);
    order.push("base");
    order.extend(entries.iter().map(|(key, _)| *key));
    render_ordered(&doc, &order)
}

/// Resolves the `base` theme name, treating a blank override as absent.
fn base_theme(crush: Option<&CrushOverrides>) -> &str {
    crush
        .and_then(|overrides| overrides.base.as_deref())
        .map(str::trim)
        .filter(|base| !base.is_empty())
        .unwrap_or(BASE_FALLBACK)
}

/// Builds the 56 palette entries in Crush's key order.
///
/// `p` = `theme.palette`, `s` = `theme.syntax`, `d` = `theme.diff`,
/// `u` = `theme.ui`. "Mixed toward X (~N%)" is `a.mix_oklch(x, n / 100)`; an
/// L5 `overrides.crush.<key>` replaces the derivation whenever it is set.
fn palette_entries(
    theme: &ResolvedTheme,
    crush: Option<&CrushOverrides>,
) -> Vec<(&'static str, Color)> {
    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let u = &theme.ui;
    let base = p.surfaces.base;

    let pick = |pinned: Option<Color>, derived: Color| pinned.unwrap_or(derived);
    let pin = |field: fn(&CrushOverrides) -> Option<Color>| crush.and_then(field);

    vec![
        ("primary", p.accents.primary),
        ("secondary", p.accents.secondary),
        ("accent", p.accents.tertiary),
        ("keyword", pick(pin(|o| o.keyword), s.keyword)),
        ("fg_base", p.text.primary),
        ("fg_subtle", p.text.secondary),
        (
            "fg_more_subtle",
            pick(pin(|o| o.fg_more_subtle), p.text.muted),
        ),
        (
            "fg_most_subtle",
            pick(
                pin(|o| o.fg_most_subtle),
                p.text.muted.mix_oklch(base, 0.40),
            ),
        ),
        ("bg_base", base),
        (
            "bg_most_visible",
            pick(pin(|o| o.bg_most_visible), p.surfaces.surface2),
        ),
        (
            "bg_less_visible",
            pick(pin(|o| o.bg_less_visible), p.surfaces.surface1),
        ),
        (
            "bg_least_visible",
            pick(pin(|o| o.bg_least_visible), p.surfaces.surface0),
        ),
        ("on_primary", pick(pin(|o| o.on_primary), p.text.inverse)),
        ("separator", pick(pin(|o| o.separator), u.border)),
        (
            "destructive",
            pick(pin(|o| o.destructive), p.semantic.error),
        ),
        (
            "destructive_subtle",
            pick(
                pin(|o| o.destructive_subtle),
                p.semantic.error.mix_oklch(base, 0.55),
            ),
        ),
        ("error", p.semantic.error),
        ("warning", p.semantic.warning),
        (
            "warning_subtle",
            pick(
                pin(|o| o.warning_subtle),
                p.semantic.warning.mix_oklch(base, 0.55),
            ),
        ),
        ("attention", pick(pin(|o| o.attention), p.semantic.warning)),
        ("busy", pick(pin(|o| o.busy), p.accents.secondary)),
        ("info", p.semantic.info),
        (
            "info_more_subtle",
            pick(
                pin(|o| o.info_more_subtle),
                p.semantic.info.mix_oklch(base, 0.35),
            ),
        ),
        (
            "info_most_subtle",
            pick(
                pin(|o| o.info_most_subtle),
                p.semantic.info.mix_oklch(base, 0.60),
            ),
        ),
        ("success", p.semantic.success),
        (
            "success_more_subtle",
            pick(
                pin(|o| o.success_more_subtle),
                p.semantic.success.mix_oklch(base, 0.35),
            ),
        ),
        (
            "success_most_subtle",
            pick(
                pin(|o| o.success_most_subtle),
                p.semantic.success.mix_oklch(base, 0.60),
            ),
        ),
        ("diff_insert_fg", d.add_fg),
        (
            "diff_insert_code_bg",
            pick(pin(|o| o.diff_insert_code_bg), d.add_bg),
        ),
        (
            "diff_insert_gutter_bg",
            pick(
                pin(|o| o.diff_insert_gutter_bg),
                d.add_bg.mix_oklch(base, 0.30),
            ),
        ),
        ("diff_delete_fg", d.delete_fg),
        (
            "diff_delete_code_bg",
            pick(pin(|o| o.diff_delete_code_bg), d.delete_bg),
        ),
        (
            "diff_delete_gutter_bg",
            pick(
                pin(|o| o.diff_delete_gutter_bg),
                d.delete_bg.mix_oklch(base, 0.30),
            ),
        ),
        ("yolo", pick(pin(|o| o.yolo), p.semantic.error)),
        ("plan", pick(pin(|o| o.plan), p.accents.secondary)),
        (
            "plan_more_subtle",
            pick(
                pin(|o| o.plan_more_subtle),
                p.accents.secondary.mix_oklch(base, 0.55),
            ),
        ),
        ("button", pick(pin(|o| o.button), p.accents.primary)),
        (
            "button_subtle",
            pick(pin(|o| o.button_subtle), p.surfaces.surface1),
        ),
        (
            "button_inactive",
            pick(pin(|o| o.button_inactive), p.surfaces.surface0),
        ),
        (
            "button_hovered",
            pick(
                pin(|o| o.button_hovered),
                p.accents.primary.mix_oklch(Color::WHITE, 0.20),
            ),
        ),
        ("ansi_black", p.ansi.black),
        ("ansi_red", p.ansi.red),
        ("ansi_green", p.ansi.green),
        ("ansi_yellow", p.ansi.yellow),
        ("ansi_blue", p.ansi.blue),
        ("ansi_magenta", p.ansi.magenta),
        ("ansi_cyan", p.ansi.cyan),
        ("ansi_white", p.ansi.white),
        ("ansi_bright_black", p.ansi.bright_black),
        ("ansi_bright_red", p.ansi.bright_red),
        ("ansi_bright_green", p.ansi.bright_green),
        ("ansi_bright_yellow", p.ansi.bright_yellow),
        ("ansi_bright_blue", p.ansi.bright_blue),
        ("ansi_bright_magenta", p.ansi.bright_magenta),
        ("ansi_bright_cyan", p.ansi.bright_cyan),
        ("ansi_bright_white", p.ansi.bright_white),
    ]
}

/// Pretty-prints `doc` with `order` first, then any remaining keys in map order.
///
/// [`super::pretty_theme_json`] cannot render the top level here: serde_json's
/// `Map` is `BTreeMap`-backed in this workspace (`preserve_order` is off), so
/// `{doc:#}` would sort the keys alphabetically and put `accent` before `base`.
/// The layout produced below is byte-identical to `pretty_theme_json` for a
/// flat object — two-space indent, `": "` separator, one trailing newline —
/// but keeps the documented key order. Keys a passthrough added (or every key,
/// if a passthrough deleted them all) still come out deterministically.
fn render_ordered(doc: &serde_json::Value, order: &[&str]) -> String {
    let Some(map) = doc.as_object() else {
        return super::pretty_theme_json(doc);
    };

    let mut keys: Vec<&str> = Vec::with_capacity(map.len());
    for key in order {
        if map.contains_key(*key) && !keys.contains(key) {
            keys.push(key);
        }
    }
    for key in map.keys() {
        if !keys.contains(&key.as_str()) {
            keys.push(key.as_str());
        }
    }
    if keys.is_empty() {
        return "{}\n".to_string();
    }

    let mut out = String::with_capacity(64 * keys.len());
    out.push_str("{\n");
    let mut first = true;
    for key in &keys {
        let Some(value) = map.get(*key) else { continue };
        if !first {
            out.push_str(",\n");
        }
        first = false;
        out.push_str("  ");
        push_json_string(&mut out, key);
        out.push_str(": ");
        push_pretty_value(&mut out, value);
    }
    out.push_str("\n}\n");
    out
}

/// Appends `raw` as a quoted, escaped JSON string.
fn push_json_string(out: &mut String, raw: &str) {
    match serde_json::to_string(raw) {
        Ok(quoted) => out.push_str(&quoted),
        Err(_) => out.push_str("\"\""),
    }
}

/// Appends `value` pretty-printed at nesting depth one.
///
/// Continuation lines are re-indented by two spaces so a nested passthrough
/// object or array lands exactly where serde_json's pretty printer would put
/// it inside the surrounding object.
fn push_pretty_value(out: &mut String, value: &serde_json::Value) {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_string());
    let mut lines = pretty.lines();
    if let Some(head) = lines.next() {
        out.push_str(head);
    }
    for line in lines {
        out.push('\n');
        out.push_str("  ");
        out.push_str(line);
    }
}
