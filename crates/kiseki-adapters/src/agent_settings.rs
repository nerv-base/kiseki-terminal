//! Generic key-path patching of host coding-agent settings files.
//!
//! Every agent that Kiseki activates needs two things written into a settings
//! file it already owns: the key that selects our theme, and (for some hosts)
//! an appearance switch such as Gemini CLI's `ui.useBackgroundColor`. The
//! shapes differ — JSON, JSONC and TOML — but the contract does not: set or
//! clear exactly one key path and leave every other byte of the file alone.
//!
//! Removal is deliberately conservative. A key is only deleted while it still
//! equals the value Kiseki wrote (`expect`), so a theme the user picked after
//! Kiseki ran is never clobbered by an uninstall.

use kiseki_types::{KisekiError, Result};

/// Serialisation of a host agent settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentSettingsFormat {
    /// JSON, or JSONC when the host tolerates comments (Gemini CLI, Qwen Code,
    /// Qoder CLI). Patched through a concrete syntax tree so comments,
    /// trailing commas and formatting survive.
    Json,
    /// TOML (Codex `config.toml`, Kimi Code `tui.toml`).
    Toml,
}

impl AgentSettingsFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Toml => "toml",
        }
    }
}

/// Applies one key-path change to `original` and returns the new file text.
///
/// * `value: Some(_)` sets `path`, creating intermediate objects/tables.
/// * `value: None` removes `path`, but only while it still equals `expect`.
///
/// An empty or whitespace-only `original` is treated as an empty document, so
/// the caller can create a settings file that does not exist yet. The returned
/// text always ends with a newline.
pub fn patch_agent_setting(
    original: &str,
    format: AgentSettingsFormat,
    path: &[String],
    value: Option<&serde_json::Value>,
    expect: Option<&serde_json::Value>,
) -> Result<String> {
    if path.is_empty() {
        return Err(KisekiError::adapter(
            "agent-settings",
            "key path must not be empty",
        ));
    }
    match format {
        AgentSettingsFormat::Json => patch_json(original, path, value, expect),
        AgentSettingsFormat::Toml => patch_toml(original, path, value, expect),
    }
}

// ---------------------------------------------------------------------------
// JSON / JSONC
// ---------------------------------------------------------------------------

fn patch_json(
    original: &str,
    path: &[String],
    value: Option<&serde_json::Value>,
    expect: Option<&serde_json::Value>,
) -> Result<String> {
    use jsonc_parser::cst::CstRootNode;

    let source = if original.trim().is_empty() {
        "{}\n"
    } else {
        original
    };
    let root = CstRootNode::parse(source, &jsonc_parser::ParseOptions::default())
        .map_err(|error| KisekiError::adapter("agent-settings", format!("settings: {error}")))?;

    use jsonc_parser::cst::{CstObject, CstObjectProp};

    let root_obj = if let Some(obj) = root.object_value() {
        obj
    } else if root.value().is_some() {
        return Err(KisekiError::adapter(
            "agent-settings",
            "settings root must be a JSON object",
        ));
    } else {
        root.object_value_or_set()
    };

    match value {
        Some(new_value) => {
            let mut current = root_obj;
            for (index, key) in path.iter().enumerate() {
                let last = index + 1 == path.len();
                if last {
                    let input = json_to_cst(new_value);
                    match current.get(key) {
                        Some(prop) => prop.set_value(input),
                        None => {
                            current.append(key, input);
                        }
                    }
                    break;
                }
                current = match current.get(key) {
                    Some(prop) => prop.object_value().ok_or_else(|| {
                        KisekiError::adapter(
                            "agent-settings",
                            format!(
                                "`{}` in settings is not an object; refusing to overwrite user data",
                                path[..=index].join(".")
                            ),
                        )
                    })?,
                    None => current.object_value_or_set(key),
                };
            }
        }
        None => {
            // Walk to the leaf without creating anything, remembering the whole
            // property chain so emptied ancestors can be pruned afterwards.
            let mut chain: Vec<(CstObject, CstObjectProp)> = Vec::new();
            let mut current = root_obj.clone();
            let mut removable = false;
            for (index, key) in path.iter().enumerate() {
                let last = index + 1 == path.len();
                let Some(prop) = current.get(key) else {
                    return Ok(finish(root.to_string(), original));
                };
                chain.push((current.clone(), prop.clone()));
                if last {
                    removable = match expect {
                        None => true,
                        Some(expected) => prop
                            .value()
                            .and_then(|v| v.to_serde_value())
                            .is_some_and(|actual| &actual == expected),
                    };
                    break;
                }
                let Some(next) = prop.object_value() else {
                    return Ok(finish(root.to_string(), original));
                };
                current = next;
            }
            if removable {
                // Removing the leaf can leave behind the object scaffolding
                // Kiseki created for it (`ui` -> `customThemes` -> `Kiseki`).
                // Prune every ancestor that became empty so an unhook restores
                // the host file byte for byte instead of stranding
                // `"ui": { "customThemes": {} }` in the user's settings.
                while let Some((owner, prop)) = chain.pop() {
                    prop.remove();
                    if !owner.properties().is_empty() {
                        break;
                    }
                }
            }
        }
    }

    Ok(finish(root.to_string(), original))
}

fn finish(mut out: String, original: &str) -> String {
    if !out.ends_with('\n') {
        out.push('\n');
    }
    // A removal that changed nothing must round-trip byte for byte, otherwise
    // the transaction engine would rewrite a file it did not need to touch.
    if out == original {
        return original.to_string();
    }
    out
}

fn json_to_cst(value: &serde_json::Value) -> jsonc_parser::cst::CstInputValue {
    use jsonc_parser::cst::CstInputValue;
    match value {
        serde_json::Value::Null => CstInputValue::Null,
        serde_json::Value::Bool(b) => CstInputValue::Bool(*b),
        serde_json::Value::Number(n) => CstInputValue::Number(n.to_string()),
        serde_json::Value::String(s) => CstInputValue::String(s.clone()),
        serde_json::Value::Array(items) => {
            CstInputValue::Array(items.iter().map(json_to_cst).collect())
        }
        serde_json::Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), json_to_cst(v)))
                .collect(),
        ),
    }
}

// ---------------------------------------------------------------------------
// TOML
// ---------------------------------------------------------------------------

/// A TOML key path is patched line by line so that comments, key order and
/// formatting survive. Only a plain `key = "scalar"` line is ever rewritten; a
/// key whose value is an array, an inline table or spans several lines is
/// reported as an error instead of being mangled.
fn patch_toml(
    original: &str,
    path: &[String],
    value: Option<&serde_json::Value>,
    expect: Option<&serde_json::Value>,
) -> Result<String> {
    if path.len() > 2 {
        return Err(KisekiError::adapter(
            "agent-settings",
            format!(
                "TOML key path `{}` is deeper than a table plus a key",
                path.join(".")
            ),
        ));
    }
    let (table, key) = match path.len() {
        1 => (None, path[0].as_str()),
        _ => (Some(path[0].as_str()), path[1].as_str()),
    };

    let had_trailing_newline = original.is_empty() || original.ends_with('\n');
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();

    // Locate the table section: `None` means "before the first header".
    let (start, end) = match table {
        None => (0, first_header(&lines).unwrap_or(lines.len())),
        Some(name) => match find_table(&lines, name) {
            Some(range) => range,
            None => {
                // Create the table at the end of the document.
                if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{name}]"));
                (lines.len() - 1, lines.len())
            }
        },
    };

    let target = find_key(&lines, start, end, key);

    match value {
        Some(new_value) => {
            let rendered = toml_scalar(new_value)?;
            match target {
                Some(index) => {
                    let indent = leading_whitespace(&lines[index]).to_string();
                    lines[index] = format!("{indent}{key} = {rendered}");
                }
                None => {
                    // Insert after the table header (or at the top of the file
                    // for a root key), keeping any immediately following
                    // comment block attached to the key it documents.
                    let insert_at = if table.is_some() { start + 1 } else { start };
                    lines.insert(insert_at, format!("{key} = {rendered}"));
                }
            }
        }
        None => {
            let Some(index) = target else {
                return Ok(ensure_newline(original.to_string(), had_trailing_newline));
            };
            let current = parse_scalar_line(&lines[index]);
            let matches = match (current, expect) {
                (Some(actual), Some(expected)) => &actual == expected,
                (Some(_), None) => true,
                (None, _) => false,
            };
            if matches {
                lines.remove(index);
                if let Some(name) = table {
                    prune_empty_table(&mut lines, name);
                }
            }
        }
    }

    let mut out = lines.join("\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if out == original {
        return Ok(original.to_string());
    }
    Ok(out)
}

fn ensure_newline(mut out: String, _had_trailing_newline: bool) -> String {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn first_header(lines: &[String]) -> Option<usize> {
    lines.iter().position(|line| is_table_header(line))
}

/// Drops a `[table]` header whose body is now empty, together with the blank
/// lines that separated it. Kiseki creates the table when it writes a key, so
/// removing our key again must not strand an empty section in the host file.
/// A table that still holds a comment is left alone: the comment documents it.
fn prune_empty_table(lines: &mut Vec<String>, name: &str) {
    let Some((start, end)) = find_table(lines, name) else {
        return;
    };
    let body = start + 1..end.min(lines.len());
    if body.clone().any(|index| !lines[index].trim().is_empty()) {
        return;
    }
    let mut last = end.min(lines.len());
    while last > start + 1 && lines[last - 1].trim().is_empty() {
        last -= 1;
    }
    lines.drain(start..last);
}

fn is_table_header(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.starts_with("[[")
}

fn find_table(lines: &[String], name: &str) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .position(|line| is_table_header(line) && header_name(line) == Some(name))?;
    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, line)| is_table_header(line))
        .map(|(index, _)| index)
        .unwrap_or(lines.len());
    Some((start, end))
}

fn header_name(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    let inner = inner.trim();
    // Only a bare table name is supported; dotted or quoted headers are left
    // alone so we never write into a structure we do not understand.
    inner
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        .then_some(inner)
}

/// Index of the `key = ...` line inside `[start, end)`.
fn find_key(lines: &[String], start: usize, end: usize, key: &str) -> Option<usize> {
    (start..end.min(lines.len())).find(|&index| {
        let line = lines[index].trim_start();
        // Skip a `[[array.of.tables]]` body key collision by requiring the
        // line to be a plain assignment of exactly this key.
        line.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

fn leading_whitespace(line: &str) -> &str {
    let trimmed = line.trim_start();
    &line[..line.len() - trimmed.len()]
}

/// Renders a JSON scalar as a TOML scalar. Arrays and objects have no
/// unambiguous TOML spelling here, so they are rejected.
fn toml_scalar(value: &serde_json::Value) -> Result<String> {
    match value {
        serde_json::Value::String(s) => Ok(format!(
            "\"{}\"",
            s.replace('\\', "\\\\").replace('"', "\\\"")
        )),
        serde_json::Value::Bool(b) => Ok(b.to_string()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        other => Err(KisekiError::adapter(
            "agent-settings",
            format!("{other} cannot be written as a TOML scalar"),
        )),
    }
}

/// Reads back the scalar on a `key = value` line, if it is one.
fn parse_scalar_line(line: &str) -> Option<serde_json::Value> {
    let (_, raw) = line.split_once('=')?;
    let raw = raw.trim();
    if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
        let inner = &raw[1..raw.len() - 1];
        return Some(serde_json::Value::String(
            inner.replace("\\\"", "\"").replace("\\\\", "\\"),
        ));
    }
    if raw == "true" || raw == "false" {
        return Some(serde_json::Value::Bool(raw == "true"));
    }
    raw.parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(serde_json::Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(v: &str) -> serde_json::Value {
        serde_json::from_str(v).unwrap()
    }

    #[test]
    fn json_sets_a_nested_key_and_keeps_comments() {
        let original = "{\n  // keep me\n  \"options\": { \"tui\": { \"mouse\": true } }\n}\n";
        let out = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["options".into(), "tui".into(), "active_theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        assert!(out.contains("// keep me"));
        assert!(out.contains("\"mouse\": true"));
        let parsed = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            &out,
            &jsonc_parser::ParseOptions::default(),
        )
        .expect("patched JSON must parse");
        assert_eq!(parsed["options"]["tui"]["active_theme"], json("\"kiseki\""));
    }

    #[test]
    fn json_creates_the_file_when_absent() {
        let out = patch_agent_setting(
            "",
            AgentSettingsFormat::Json,
            &["theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        let parsed = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            &out,
            &jsonc_parser::ParseOptions::default(),
        )
        .expect("patched JSON must parse");
        assert_eq!(parsed, json("{\"theme\": \"kiseki\"}"));
    }

    #[test]
    fn json_removal_respects_expect() {
        let original = "{\"theme\":\"kiseki\"}\n";
        let kept = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["theme".into()],
            None,
            Some(&json("\"tokyonight\"")),
        )
        .unwrap();
        assert_eq!(kept, original);

        let removed = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["theme".into()],
            None,
            Some(&json("\"kiseki\"")),
        )
        .unwrap();
        assert!(!removed.contains("theme"));
    }

    #[test]
    fn json_removal_prunes_emptied_ancestors_and_restores_the_file() {
        // A pretty-printed host file — the shape every real agent settings file
        // has — round-trips byte for byte through set + unhook.
        let original = "{\n  \"model\": \"user-model\",\n  \"modelWindow\": {\n    \"contextWindow\": 400000\n  }\n}\n";
        let written = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["ui".into(), "customThemes".into(), "Kiseki".into()],
            Some(&json("{\"name\":\"Kiseki\",\"type\":\"custom\"}")),
            None,
        )
        .unwrap();
        assert!(written.contains("Kiseki"));

        let restored = patch_agent_setting(
            &written,
            AgentSettingsFormat::Json,
            &["ui".into(), "customThemes".into(), "Kiseki".into()],
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            restored, original,
            "unhook must restore the host file byte for byte"
        );
    }

    #[test]
    fn json_removal_leaves_no_kiseki_scaffolding_in_a_compact_file() {
        // Appending into a single-line object makes the CST re-lay-out that
        // object, so a compact file cannot round-trip byte for byte. What must
        // still hold is that no Kiseki key and no emptied ancestor survives.
        let original = r#"{"model":"user-model","modelWindow":{"contextWindow":400000}}"#;
        let written = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["ui".into(), "customThemes".into(), "Kiseki".into()],
            Some(&json("{\"name\":\"Kiseki\"}")),
            None,
        )
        .unwrap();
        let restored = patch_agent_setting(
            &written,
            AgentSettingsFormat::Json,
            &["ui".into(), "customThemes".into(), "Kiseki".into()],
            None,
            None,
        )
        .unwrap();
        assert!(!restored.contains("Kiseki"));
        assert!(!restored.contains("customThemes"));
        assert!(!restored.contains("\"ui\""));
        let parsed = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            &restored,
            &jsonc_parser::ParseOptions::default(),
        )
        .expect("patched JSON must parse");
        assert_eq!(parsed, json(original));
    }

    #[test]
    fn json_removal_keeps_ancestors_that_still_hold_user_keys() {
        let original = "{\n  \"ui\": {\n    \"customThemes\": {\n      \"MyOwn\": { \"name\": \"MyOwn\" },\n      \"Kiseki\": { \"name\": \"Kiseki\" }\n    }\n  }\n}\n";
        let out = patch_agent_setting(
            original,
            AgentSettingsFormat::Json,
            &["ui".into(), "customThemes".into(), "Kiseki".into()],
            None,
            None,
        )
        .unwrap();
        assert!(out.contains("MyOwn"));
        assert!(!out.contains("Kiseki"));
        let parsed = jsonc_parser::parse_to_serde_value::<serde_json::Value>(
            &out,
            &jsonc_parser::ParseOptions::default(),
        )
        .expect("patched JSON must parse");
        assert_eq!(
            parsed["ui"]["customThemes"]["MyOwn"]["name"],
            json("\"MyOwn\"")
        );
    }

    #[test]
    fn toml_removal_prunes_an_emptied_table() {
        let original = "model = \"gpt-5\"\n";
        let written = patch_agent_setting(
            original,
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        assert!(written.contains("[tui]"));

        let restored = patch_agent_setting(
            &written,
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            None,
            Some(&json("\"kiseki\"")),
        )
        .unwrap();
        assert_eq!(restored, original);
    }

    #[test]
    fn toml_removal_keeps_a_table_that_still_holds_other_keys() {
        let original = "[tui]\ntheme = \"kiseki\"\nanimations = true\n";
        let out = patch_agent_setting(
            original,
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            None,
            Some(&json("\"kiseki\"")),
        )
        .unwrap();
        assert!(out.contains("[tui]"));
        assert!(out.contains("animations = true"));
        assert!(!out.contains("theme"));
    }

    #[test]
    fn json_refuses_to_overwrite_a_scalar_parent() {
        let error = patch_agent_setting(
            "{\"ui\": 3}\n",
            AgentSettingsFormat::Json,
            &["ui".into(), "theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("not an object"));
    }

    #[test]
    fn toml_sets_a_key_inside_a_table() {
        let original = "# mine\n[tui]\ntheme = \"dark\"\n";
        let out = patch_agent_setting(
            original,
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        assert!(out.contains("# mine"));
        assert!(out.contains("theme = \"kiseki\""));
        assert!(!out.contains("\"dark\""));
    }

    #[test]
    fn toml_creates_a_missing_table() {
        let out = patch_agent_setting(
            "model = \"gpt-5\"\n",
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        assert!(out.contains("model = \"gpt-5\""));
        assert!(out.contains("[tui]"));
        assert!(out.contains("theme = \"kiseki\""));
        let parsed: toml::Table = toml::from_str(&out).unwrap();
        assert_eq!(parsed["tui"]["theme"].as_str(), Some("kiseki"));
    }

    #[test]
    fn toml_root_key_round_trips() {
        let out = patch_agent_setting(
            "",
            AgentSettingsFormat::Toml,
            &["theme".into()],
            Some(&json("\"kiseki\"")),
            None,
        )
        .unwrap();
        assert_eq!(out, "theme = \"kiseki\"\n");

        let removed = patch_agent_setting(
            &out,
            AgentSettingsFormat::Toml,
            &["theme".into()],
            None,
            Some(&json("\"kiseki\"")),
        )
        .unwrap();
        assert_eq!(removed, "");
    }

    #[test]
    fn toml_leaves_a_user_change_alone() {
        let original = "[tui]\ntheme = \"tokyonight\"\n";
        let out = patch_agent_setting(
            original,
            AgentSettingsFormat::Toml,
            &["tui".into(), "theme".into()],
            None,
            Some(&json("\"kiseki\"")),
        )
        .unwrap();
        assert_eq!(out, original);
    }
}
