//! Target-format escaping.
//!
//! Schema validation already constrains theme input, but the compiler is the
//! last line of defence before a value reaches a line-oriented config file or a
//! shell script. Every helper here is deliberately conservative: it either
//! quotes correctly for the target language or strips the characters that make
//! escaping ambiguous.

use kiseki_types::{KisekiError, Result};

/// Removes characters that could break out of a config value or a template.
///
/// Used for human-facing labels (prompt badges, fastfetch titles) where the
/// correct behaviour is "show something safe", not "fail the switch".
pub fn sanitize_text(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut count = 0usize;
    for ch in raw.chars() {
        if count >= max_len {
            break;
        }
        if ch.is_control() {
            continue;
        }
        if matches!(
            ch,
            '`' | '$' | ';' | '|' | '&' | '<' | '>' | '\\' | '"' | '\'' | '{' | '}'
        ) {
            continue;
        }
        out.push(ch);
        count += 1;
    }
    let trimmed = out.trim();
    if trimmed.len() == out.len() {
        out
    } else {
        trimmed.to_string()
    }
}

/// Quotes a value for a POSIX shell single-quoted string.
///
/// Inside single quotes the shell expands nothing, so `$`, backticks and `;`
/// are inert. The only character needing work is the single quote itself.
pub fn shell_single_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if ch == '\'' {
            out.push_str(r"'\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Every character PowerShell treats as a single-quote string delimiter.
///
/// PowerShell accepts the ASCII apostrophe and the four Unicode "curly"
/// single quotes as literal-string delimiters, so all five must be doubled.
const POWERSHELL_QUOTE_DELIMITERS: &[char] =
    &['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// Quotes a value for a PowerShell single-quoted string.
pub fn powershell_single_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if POWERSHELL_QUOTE_DELIMITERS.contains(&ch) {
            out.push(ch);
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Encodes a PowerShell string expression using pure ASCII so Windows PowerShell
/// 5.1 parses it identically even when the host file lacks a UTF-8 BOM under a
/// non-UTF-8 system codepage (for example CP936/GBK).
pub fn powershell_ascii_string(raw: &str) -> String {
    let cleaned = strip_control(raw);
    if cleaned.is_ascii() {
        return powershell_single_quote(&cleaned);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut ascii_buf = String::new();
    for ch in cleaned.chars() {
        if ch.is_ascii() {
            ascii_buf.push(ch);
        } else {
            if !ascii_buf.is_empty() {
                parts.push(powershell_single_quote(&ascii_buf));
                ascii_buf.clear();
            }
            let code = ch as u32;
            if code <= 0xFFFF {
                parts.push(format!("[char]0x{code:04X}"));
            } else {
                parts.push(format!("[char]::ConvertFromUtf32(0x{code:X})"));
            }
        }
    }
    if !ascii_buf.is_empty() {
        parts.push(powershell_single_quote(&ascii_buf));
    }
    // PowerShell's `+` operator dispatches on the LHS type: starting with a
    // `[char]` would fail to coerce a multi-char RHS string or sum integers.
    // Prepending `''` whenever the first part is not a string literal forces
    // left-to-right string concatenation in both PS 5.1 and pwsh 7.
    if !parts.first().is_some_and(|first| first.starts_with('\'')) {
        parts.insert(0, "''".to_string());
    }
    format!("({})", parts.join(" + "))
}

/// Renders a value for a line-oriented `key = value` config (Ghostty).
///
/// Newlines, NULs and `#` are rejected because they can terminate the value or
/// start a comment; spaces are allowed and common in font family names.
pub fn conf_value(raw: &str) -> Result<String> {
    if raw
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '#' | '"'))
    {
        return Err(KisekiError::compiler(format!(
            "value {raw:?} cannot be represented safely in a line-oriented config"
        )));
    }
    Ok(raw.to_string())
}

/// Escapes a TOML basic string, including the surrounding quotes.
pub fn toml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04X}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Escapes a TOML bare key, quoting when necessary.
pub fn toml_key(raw: &str) -> String {
    let bare = !raw.is_empty()
        && raw
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'));
    if bare {
        raw.to_string()
    } else {
        toml_string(raw)
    }
}

/// Serializes a string as a JSON string literal (no surrounding array/object).
pub fn json_string(raw: &str) -> String {
    serde_json::to_string(raw).unwrap_or_else(|_| "\"\"".to_string())
}

fn strip_control(raw: &str) -> String {
    raw.chars().filter(|ch| !ch.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_single_quote_neutralises_injection() {
        assert_eq!(shell_single_quote("plain"), "'plain'");
        assert_eq!(
            shell_single_quote("$(rm -rf ~); `id` | & > <"),
            "'$(rm -rf ~); `id` | & > <'"
        );
        assert_eq!(shell_single_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_single_quote("line\nbreak"), "'linebreak'");
    }

    #[test]
    fn powershell_single_quote_doubles_quotes() {
        assert_eq!(powershell_single_quote("it's"), "'it''s'");
        assert_eq!(powershell_single_quote("$(evil); `id`"), "'$(evil); `id`'");
        assert_eq!(powershell_single_quote("a\r\nb"), "'ab'");
    }

    #[test]
    fn powershell_ascii_string_encodes_non_ascii_as_pure_ascii() {
        assert_eq!(
            powershell_ascii_string(r"C:\Users\zz\.config\kiseki"),
            r"'C:\Users\zz\.config\kiseki'"
        );
        let encoded = powershell_ascii_string("C:\\Users\\张三\\.config");
        assert!(encoded.is_ascii(), "{encoded}");
        assert!(encoded.contains("[char]0x5F20"), "{encoded}");
        assert!(encoded.contains("[char]0x4E09"), "{encoded}");
    }

    #[test]
    fn powershell_doubles_every_unicode_quote_delimiter() {
        // PowerShell treats all five characters as literal-string delimiters.
        for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
            let payload = format!("Pilot{quote}s Console");
            let quoted = powershell_single_quote(&payload);
            assert!(
                quoted.starts_with('\'') && quoted.ends_with('\''),
                "{quoted}"
            );
            let inner = &quoted[1..quoted.len() - 1];
            assert_eq!(inner.matches(quote).count(), 2, "{quoted}");
        }
        assert_eq!(
            powershell_single_quote("Pilot\u{2019}s Console"),
            "'Pilot\u{2019}\u{2019}s Console'"
        );
    }

    #[test]
    fn powershell_neutralises_unicode_apostrophe_injection() {
        for payload in [
            "x\u{2019}; Invoke-Expression 'evil",
            "it\u{2018}s `$($(evil))`",
            "a\u{201A}b\u{201B}c",
        ] {
            let quoted = powershell_single_quote(payload);
            assert!(quoted.starts_with('\''), "{quoted}");
            assert!(quoted.ends_with('\''), "{quoted}");
            let inner = &quoted[1..quoted.len() - 1];
            // Every delimiter inside the payload must appear doubled so the
            // literal string can never be closed early.
            for quote in POWERSHELL_QUOTE_DELIMITERS {
                let mut chars = inner.chars().peekable();
                while let Some(ch) = chars.next() {
                    if ch == *quote {
                        assert_eq!(
                            chars.next(),
                            Some(*quote),
                            "{quoted} has an odd run of {quote:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn conf_value_rejects_breaks_but_allows_spaces() {
        assert_eq!(
            conf_value("JetBrainsMono Nerd Font").unwrap(),
            "JetBrainsMono Nerd Font"
        );
        assert!(conf_value("a\nb").is_err());
        assert!(conf_value("a#b").is_err());
        assert!(conf_value("a\"b").is_err());
        // Windows absolute paths contain backslashes; they are literal in a
        // line-oriented config and must not fail compilation.
        assert_eq!(
            conf_value("C:\\Users\\zz\\wall.png").unwrap(),
            "C:\\Users\\zz\\wall.png"
        );
    }

    #[test]
    fn toml_string_escapes_every_quote_and_control() {
        assert_eq!(toml_string("plain"), "\"plain\"");
        assert_eq!(toml_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(toml_string("a\nb"), "\"a\\nb\"");
        assert_eq!(toml_key("primary"), "primary");
        assert_eq!(toml_key("a b"), "\"a b\"");
    }

    #[test]
    fn sanitize_text_strips_template_and_shell_metacharacters() {
        assert_eq!(sanitize_text("UNIT-02", 48), "UNIT-02");
        assert_eq!(sanitize_text("{{ .Env.SECRET }}", 48), ".Env.SECRET");
        assert_eq!(sanitize_text("a$(b);c|d&e<f>g`h`", 48), "a(b)cdefgh");
        assert_eq!(sanitize_text("  padded  ", 48), "padded");
        assert_eq!(sanitize_text("abcdef", 3), "abc");
        assert_eq!(sanitize_text("a\tb", 48), "ab");
    }

    #[test]
    fn json_string_roundtrips() {
        let raw = "a\"b\\c\n\u{7}";
        let encoded = json_string(raw);
        let decoded: String = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, raw);
    }
}
