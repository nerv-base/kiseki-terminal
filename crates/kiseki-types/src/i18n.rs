//! Lightweight zero-dependency bilingual localization primitives (`zh` / `en`).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{KisekiError, Result};

/// Active display language for CLI, TUI, and theme metadata rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// Simplified Chinese.
    #[default]
    Zh,
    /// English.
    En,
}

impl Lang {
    /// Canonical lowercase language tag (`"zh"` or `"en"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    /// True when the active language is Chinese.
    pub const fn is_zh(self) -> bool {
        matches!(self, Self::Zh)
    }

    /// True when the active language is English.
    pub const fn is_en(self) -> bool {
        matches!(self, Self::En)
    }

    /// Picks the localized value for the active language.
    #[inline]
    pub fn pick<T>(self, zh: T, en: T) -> T {
        match self {
            Self::Zh => zh,
            Self::En => en,
        }
    }

    /// Const-friendly string slice picker.
    #[inline]
    pub const fn pick_str(self, zh: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Zh => zh,
            Self::En => en,
        }
    }

    /// Parses a POSIX / BCP-47 locale tag (such as `zh_CN.UTF-8`, `en-US`,
    /// `zh-Hans`, `en_GB@euro`) into a supported [`Lang`], returning `None`
    /// for empty, `C`, `POSIX`, or unsupported locales.
    pub fn from_locale_str(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        // Strip encoding (`.UTF-8`) and modifier (`@euro`).
        let base = trimmed
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .trim();
        if base.is_empty() || base.eq_ignore_ascii_case("c") || base.eq_ignore_ascii_case("posix") {
            return None;
        }
        let primary = base
            .split(['_', '-'])
            .next()
            .unwrap_or_default();
        if primary.eq_ignore_ascii_case("zh")
            || primary.eq_ignore_ascii_case("cn")
            || primary.eq_ignore_ascii_case("chinese")
        {
            Some(Self::Zh)
        } else if primary.eq_ignore_ascii_case("en") || primary.eq_ignore_ascii_case("english") {
            Some(Self::En)
        } else {
            None
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Lang {
    type Err = KisekiError;

    fn from_str(raw: &str) -> Result<Self> {
        Self::from_locale_str(raw).ok_or_else(|| {
            KisekiError::other(format!("invalid language {raw:?}: expected zh|en"))
        })
    }
}

/// Persisted language preference in `config.toml` or CLI `--lang`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LangPreference {
    /// Detect from the system locale (falling back to English when undetected).
    #[default]
    Auto,
    /// Always use Chinese.
    Zh,
    /// Always use English.
    En,
}

impl LangPreference {
    /// True when set to [`Self::Auto`] (used to omit the default from `config.toml`).
    pub const fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    /// Resolves to a concrete [`Lang`], calling `detect` only for [`Self::Auto`].
    pub fn resolve_with<F: FnOnce() -> Lang>(self, detect: F) -> Lang {
        match self {
            Self::Auto => detect(),
            Self::Zh => Lang::Zh,
            Self::En => Lang::En,
        }
    }

    /// Returns the explicit language, or `None` when [`Self::Auto`].
    pub const fn explicit(self) -> Option<Lang> {
        match self {
            Self::Auto => None,
            Self::Zh => Some(Lang::Zh),
            Self::En => Some(Lang::En),
        }
    }
}

impl From<Lang> for LangPreference {
    fn from(lang: Lang) -> Self {
        match lang {
            Lang::Zh => Self::Zh,
            Lang::En => Self::En,
        }
    }
}

impl fmt::Display for LangPreference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LangPreference {
    type Err = KisekiError;

    fn from_str(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        Lang::from_locale_str(trimmed)
            .map(Self::from)
            .ok_or_else(|| {
                KisekiError::other(format!("invalid language {raw:?}: expected auto|zh|en"))
            })
    }
}

/// Optional bilingual text map (`{ "en": "...", "zh": "..." }`) used by theme
/// manifests and Gallery index entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zh: Option<String>,
}

impl LocalizedText {
    pub fn new(en: impl Into<String>, zh: impl Into<String>) -> Self {
        let en = en.into();
        let zh = zh.into();
        Self {
            en: (!en.trim().is_empty()).then_some(en),
            zh: (!zh.trim().is_empty()).then_some(zh),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.en.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.zh.as_deref().is_none_or(|s| s.trim().is_empty())
    }

    /// Resolves text for `lang`, falling back to the other language and then
    /// to `fallback`.
    pub fn resolve<'a>(&'a self, lang: Lang, fallback: Option<&'a str>) -> Option<&'a str> {
        let primary = match lang {
            Lang::Zh => self.zh.as_deref(),
            Lang::En => self.en.as_deref(),
        };
        let secondary = match lang {
            Lang::Zh => self.en.as_deref(),
            Lang::En => self.zh.as_deref(),
        };
        primary
            .filter(|s| !s.trim().is_empty())
            .or_else(|| secondary.filter(|s| !s.trim().is_empty()))
            .or_else(|| fallback.filter(|s| !s.trim().is_empty()))
    }

    /// True when either language variant contains the lowercased search needle.
    pub fn contains_lowercased(&self, needle_lower: &str) -> bool {
        self.en
            .as_deref()
            .is_some_and(|s| s.to_lowercase().contains(needle_lower))
            || self
                .zh
                .as_deref()
                .is_some_and(|s| s.to_lowercase().contains(needle_lower))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_posix_and_bcp47_locales() {
        assert_eq!(Lang::from_locale_str("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(Lang::from_locale_str("zh-Hans"), Some(Lang::Zh));
        assert_eq!(Lang::from_locale_str("ZH_TW"), Some(Lang::Zh));
        assert_eq!(Lang::from_locale_str("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(Lang::from_locale_str("en-GB@euro"), Some(Lang::En));
        assert_eq!(Lang::from_locale_str("C"), None);
        assert_eq!(Lang::from_locale_str("C.UTF-8"), None);
        assert_eq!(Lang::from_locale_str("POSIX"), None);
        assert_eq!(Lang::from_locale_str("ja_JP.UTF-8"), None);
        assert_eq!(Lang::from_locale_str(""), None);
    }

    #[test]
    fn preference_resolves_and_parses() {
        assert_eq!("auto".parse::<LangPreference>().unwrap(), LangPreference::Auto);
        assert_eq!("zh".parse::<LangPreference>().unwrap(), LangPreference::Zh);
        assert_eq!("en".parse::<LangPreference>().unwrap(), LangPreference::En);
        assert_eq!(
            LangPreference::Auto.resolve_with(|| Lang::En),
            Lang::En
        );
        assert_eq!(
            LangPreference::Zh.resolve_with(|| Lang::En),
            Lang::Zh
        );
    }

    #[test]
    fn localized_text_resolves_with_fallback() {
        let both = LocalizedText::new("Night sakura shrine", "夜樱绘卷");
        assert_eq!(both.resolve(Lang::En, Some("fallback")), Some("Night sakura shrine"));
        assert_eq!(both.resolve(Lang::Zh, Some("fallback")), Some("夜樱绘卷"));
        assert!(both.contains_lowercased("sakura"));
        assert!(both.contains_lowercased("夜樱"));

        let en_only = LocalizedText {
            en: Some("Only English".into()),
            zh: None,
        };
        assert_eq!(en_only.resolve(Lang::Zh, Some("fallback")), Some("Only English"));

        let empty = LocalizedText::default();
        assert_eq!(empty.resolve(Lang::En, Some("fallback")), Some("fallback"));
    }
}
