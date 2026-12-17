//! Core domain types shared by every Kiseki crate.
//!
//! This crate is intentionally dependency-light and side-effect free: it holds
//! the vocabulary (colors, appearance, rendering profiles, capabilities,
//! environment context, diagnostics) that the rest of the workspace speaks.

pub mod capability;
pub mod color;
mod color_lut;
pub mod diagnostic;
pub mod env;
pub mod error;
pub mod i18n;
pub mod policy;
pub mod prompt;
pub mod rendering;

pub use capability::CapabilityFlags;
pub use color::{Color, Oklch};
pub use diagnostic::{Diagnostic, DiagnosticReport, DiagnosticSeverity};
pub use env::{Appearance, EnvContext, Multiplexer, OsKind, PowerSource};
pub use error::{KisekiError, Result};
pub use i18n::{Lang, LangPreference, LocalizedText};
pub use policy::{AgentSurfaceMode, Durability, PromptPolicy, ThemeCategory, KNOWN_CODING_AGENTS};
pub use prompt::{PromptToolchain, PromptToolchainConfig, PromptToolchainPreset, ToolchainTier};
pub use rendering::RenderingProfile;

/// Default point-size multiplier for themes authored against Windows 96 DPI.
pub const DEFAULT_MACOS_DPI_SCALE: f64 = 1.25;

use std::path::PathBuf;

/// A validated theme identifier: either a lowercase kebab-case slug
/// (`^[a-z0-9][a-z0-9-]{1,47}$`) or a scoped community identifier
/// (`^@<owner>/<slug>$`, where `<owner>` is a lowercase GitHub handle).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThemeId(String);

impl ThemeId {
    /// Maximum accepted length of a theme slug.
    pub const MAX_LEN: usize = 48;
    /// Maximum accepted length of a GitHub owner handle.
    pub const MAX_OWNER_LEN: usize = 39;

    /// Returns true if `raw` is a valid lowercase kebab-case short slug.
    pub fn is_valid_slug(raw: &str) -> bool {
        let bytes = raw.as_bytes();
        let valid_len = (2..=Self::MAX_LEN).contains(&bytes.len());
        let valid_chars = bytes.iter().enumerate().all(|(index, byte)| {
            let ok = byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-';
            if index == 0 {
                byte.is_ascii_lowercase() || byte.is_ascii_digit()
            } else {
                ok
            }
        });
        valid_len && valid_chars && !raw.starts_with('-') && !raw.ends_with('-')
    }

    /// Returns true if `raw` is a valid lowercase namespace owner handle
    /// (GitHub username rules: 1–39 chars, `[a-z0-9-]`, no leading/trailing `-`).
    pub fn is_valid_owner(raw: &str) -> bool {
        let bytes = raw.as_bytes();
        let valid_len = (1..=Self::MAX_OWNER_LEN).contains(&bytes.len());
        let valid_chars = bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-');
        valid_len && valid_chars && !raw.starts_with('-') && !raw.ends_with('-')
    }

    /// Validates and wraps a short slug or `@owner/slug` identifier.
    pub fn new(raw: impl Into<String>) -> Result<Self> {
        let raw = raw.into();
        if let Some(rest) = raw.strip_prefix('@') {
            if let Some((owner, slug)) = rest.split_once('/') {
                if !slug.contains('/') && Self::is_valid_owner(owner) && Self::is_valid_slug(slug) {
                    return Ok(Self(raw));
                }
            }
            return Err(KisekiError::invalid_theme_id(raw));
        }
        if Self::is_valid_slug(&raw) {
            Ok(Self(raw))
        } else {
            Err(KisekiError::invalid_theme_id(raw))
        }
    }

    /// Validates a short slug (rejects `@owner/slug`). Used for `manifest.json#id`.
    pub fn new_slug(raw: impl Into<String>) -> Result<Self> {
        let raw = raw.into();
        if Self::is_valid_slug(&raw) {
            Ok(Self(raw))
        } else {
            Err(KisekiError::invalid_theme_id(raw))
        }
    }

    /// Builds a canonical lowercase `@owner/slug` scoped theme identifier.
    pub fn new_scoped(owner: &str, slug: &str) -> Result<Self> {
        let owner_lc = owner.trim().to_ascii_lowercase();
        let slug_lc = slug.trim().to_ascii_lowercase();
        if Self::is_valid_owner(&owner_lc) && Self::is_valid_slug(&slug_lc) {
            Ok(Self(format!("@{owner_lc}/{slug_lc}")))
        } else {
            Err(KisekiError::invalid_theme_id(format!("@{owner}/{slug}")))
        }
    }

    /// Parses user input tolerating `@Owner/slug`, `owner/slug`, or `slug`.
    pub fn parse_normalized(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix('@') {
            let Some((owner, slug)) = rest.split_once('/') else {
                return Err(KisekiError::invalid_theme_id(trimmed));
            };
            return Self::new_scoped(owner, slug);
        }
        if let Some((owner, slug)) = trimmed.split_once('/') {
            if !slug.contains('/') {
                return Self::new_scoped(owner, slug);
            }
            return Err(KisekiError::invalid_theme_id(trimmed));
        }
        Self::new_slug(trimmed)
    }

    /// True when this identifier is namespace-scoped (`@owner/slug`).
    pub fn is_scoped(&self) -> bool {
        self.0.starts_with('@')
    }

    /// Namespace owner without leading `@` for scoped IDs, or `None` for short slugs.
    pub fn owner(&self) -> Option<&str> {
        self.0
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .map(|(owner, _)| owner)
    }

    /// Trailing theme slug (`yanami-anna` for both `yanami-anna` and `@zzstar101/yanami-anna`).
    pub fn slug(&self) -> &str {
        self.0
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .map(|(_, slug)| slug)
            .unwrap_or(&self.0)
    }

    /// Safe relative store path (`<slug>` or `@<owner>/<slug>`).
    pub fn store_rel_path(&self) -> PathBuf {
        if let Some(owner) = self.owner() {
            PathBuf::from(format!("@{owner}")).join(self.slug())
        } else {
            PathBuf::from(self.slug())
        }
    }

    /// Single-segment filesystem-safe key (`<owner>--<slug>` or `<slug>`).
    pub fn safe_filename_key(&self) -> String {
        if let Some(owner) = self.owner() {
            format!("{owner}--{}", self.slug())
        } else {
            self.0.clone()
        }
    }

    /// Returns the identifier as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes the identifier, returning the inner `String`.
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Display for ThemeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ThemeId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for ThemeId {
    type Err = KisekiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

impl serde::Serialize for ThemeId {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> serde::Deserialize<'de> for ThemeId {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::new(raw).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_theme_ids() {
        for id in [
            "nerv-eva",
            "a1",
            "starlight-8bit",
            "kyoto-sakura",
            "@zzstar101/yanami-anna",
            "@nerv-base/tokyo-midnight",
        ] {
            assert!(ThemeId::new(id).is_ok(), "{id} should be valid");
        }
        let scoped = ThemeId::new("@zzstar101/yanami-anna").unwrap();
        assert!(scoped.is_scoped());
        assert_eq!(scoped.owner(), Some("zzstar101"));
        assert_eq!(scoped.slug(), "yanami-anna");
        assert_eq!(scoped.safe_filename_key(), "zzstar101--yanami-anna");
        assert_eq!(
            ThemeId::parse_normalized("ZZStar101/Yanami-Anna")
                .unwrap()
                .as_str(),
            "@zzstar101/yanami-anna"
        );
    }

    #[test]
    fn rejects_invalid_theme_ids() {
        for id in [
            "",
            "a",
            "Nerv-Eva",
            "-nerv",
            "nerv-",
            "nerv eva",
            "nerv_eva",
            "nerv/eva",
            "@",
            "@/yanami-anna",
            "@-bad/yanami-anna",
            "@bad-/yanami-anna",
            "@owner/a/b",
            "@../yanami-anna",
            "@owner/../evil",
            "@Upper/yanami-anna",
        ] {
            assert!(ThemeId::new(id).is_err(), "{id:?} should be rejected");
        }
        let long = "a".repeat(ThemeId::MAX_LEN + 1);
        assert!(ThemeId::new(long).is_err());
    }
}
