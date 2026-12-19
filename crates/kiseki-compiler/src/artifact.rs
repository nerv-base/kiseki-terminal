//! In-memory artefact map produced by the compiler.
//!
//! Keys are slash-separated paths relative to `<kiseki_config>/generated/`.
//! The compiler never touches the filesystem: it returns this map and the
//! transaction engine decides what to write, journal and roll back.

use std::borrow::Borrow;
use std::collections::BTreeMap;

use kiseki_types::{KisekiError, Result};

/// A validated relative artefact path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactPath(String);

impl ArtifactPath {
    /// Validates a relative path (no absolute roots, no `..`, no backslashes).
    pub fn new(raw: impl Into<String>) -> Result<Self> {
        let raw = raw.into();
        let bytes = raw.as_bytes();
        if bytes.is_empty() {
            return Err(KisekiError::unsafe_path("", "path must not be empty"));
        }
        if bytes[0] == b'/' {
            return Err(KisekiError::unsafe_path(&raw, "path must be relative"));
        }
        if bytes.contains(&b'\\') {
            return Err(KisekiError::unsafe_path(
                &raw,
                "path must use '/' separators",
            ));
        }
        if raw
            .split('/')
            .any(|segment| segment == ".." || segment == "." || segment.is_empty())
        {
            return Err(KisekiError::unsafe_path(
                &raw,
                "path must not contain '.', '..' or empty segments",
            ));
        }
        if !bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
        {
            return Err(KisekiError::unsafe_path(
                &raw,
                "path contains characters outside [A-Za-z0-9._-]",
            ));
        }
        Ok(Self(raw))
    }

    pub(crate) fn new_known(raw: &'static str) -> Self {
        debug_assert!(
            Self::new(raw).is_ok(),
            "invalid static artifact path: {raw}"
        );
        Self(raw.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Display for ArtifactPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ArtifactPath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for ArtifactPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// Every text artefact one compiled theme produces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtifactMap {
    entries: BTreeMap<ArtifactPath, String>,
}

impl ArtifactMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: impl Into<String>, content: impl Into<String>) -> Result<()> {
        self.entries
            .insert(ArtifactPath::new(path)?, content.into());
        Ok(())
    }

    pub(crate) fn insert_known(&mut self, path: &'static str, content: String) {
        self.entries.insert(ArtifactPath::new_known(path), content);
    }

    pub fn get(&self, path: &str) -> Option<&str> {
        self.entries.get(path).map(String::as_str)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.entries.contains_key(path)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Deterministic iteration order (sorted by path).
    pub fn iter(&self) -> impl Iterator<Item = (&ArtifactPath, &String)> {
        self.entries.iter()
    }

    pub fn paths(&self) -> Vec<&str> {
        self.entries.keys().map(ArtifactPath::as_str).collect()
    }

    /// Renders a compact JSON description, used by `--json` output and tests.
    pub fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for (path, content) in &self.entries {
            map.insert(
                path.as_str().to_string(),
                serde_json::Value::String(content.clone()),
            );
        }
        serde_json::Value::Object(map)
    }
}

/// Canonical artefact names.
pub mod names {
    pub const GHOSTTY_CONF: &str = "ghostty.conf";
    pub const KITTY_CONF: &str = "kitty.conf";
    pub const WEZTERM_LUA: &str = "wezterm.lua";
    pub const ITERM2_DYNAMIC_PROFILE: &str = "iterm2-dynamic-profile.json";
    pub const ALACRITTY_TOML: &str = "alacritty.toml";
    pub const APPLE_TERMINAL_VISUAL: &str = "apple-terminal.json";
    pub const ENV_ZSH: &str = "env.zsh";
    pub const ENV_PS1: &str = "env.ps1";
    pub const ENV_BASH: &str = "env.bash";
    pub const ENV_FISH: &str = "env.fish";
    pub const PROMPT_OMP: &str = "prompt.omp.json";
    pub const PROMPT_OMP_PALETTE: &str = "prompt.omp.palette.json";
    pub const STARSHIP_PALETTE: &str = "starship-palette.toml";
    pub const FASTFETCH: &str = "fastfetch.jsonc";
    pub const WT_VISUAL: &str = "wt-visual.json";
    pub const SHADER_GLSL: &str = "shaders/active.glsl";
    pub const SHADER_HLSL: &str = "shaders/active.hlsl";
    // Tier 2 ecosystem artefacts (RFC-0003 §4)
    pub const NVIM_LUA: &str = "nvim/kiseki.lua";
    pub const VIM_VIM: &str = "vim/kiseki.vim";
    pub const HELIX_TOML: &str = "helix/kiseki.toml";
    pub const TMUX_CONF: &str = "tmux.conf";
    pub const ZELLIJ_KDL: &str = "zellij.kdl";
    pub const OPENCODE_JSON: &str = "opencode.json";
    pub const BAT_TMTHEME: &str = "bat/Kiseki.tmTheme";
    pub const DELTA_GITCONFIG: &str = "delta.gitconfig";
    pub const LAZYGIT_YML: &str = "lazygit.yml";
    pub const BTOP_THEME: &str = "btop/kiseki.theme";
    // Coding Agent TUI artefacts (RFC-0007 §7)
    pub const AGENTS_OPENCODE_JSON: &str = "agents/opencode.json";
    pub const AGENTS_CLAUDE_CODE_JSON: &str = "agents/claude-code.json";
    pub const AGENTS_CODEX_TMTHEME: &str = "agents/codex.tmTheme";
    pub const AGENTS_PI_JSON: &str = "agents/pi.json";
    pub const AGENTS_PI_HUD_JSON: &str = "agents/pi-hud.json";
    pub const AGENTS_PI_HUD_TS: &str = "agents/pi-kiseki-hud.ts";
    pub const AGENTS_GEMINI_CLI_JSON: &str = "agents/gemini-cli.json";
    pub const AGENTS_QWEN_CODE_JSON: &str = "agents/qwen-code.json";
    pub const AGENTS_QODER_JSON: &str = "agents/qoder.json";
    pub const AGENTS_CRUSH_JSON: &str = "agents/crush.json";
    pub const AGENTS_AGY_JSON: &str = "agents/agy.json";
    pub const AGENTS_KIMI_JSON: &str = "agents/kimi.json";
    pub const AGENTS_MINIMAX_CODE_JSON: &str = "agents/minimax-code.json";
    pub const AGENTS_STEPCODE_JSON: &str = "agents/stepcode.json";
    // Pre-compiled Coding Agent visual & shader artefacts (in-place switch & side-by-side profile)
    pub const AGENTS_SHADER_GLSL: &str = "agents/active.glsl";
    pub const AGENTS_SHADER_HLSL: &str = "agents/active.hlsl";
    pub const AGENTS_WT_VISUAL: &str = "agents/wt-visual.json";
    pub const AGENTS_GHOSTTY_CONF: &str = "agents/ghostty.conf";
    pub const AGENTS_ALACRITTY_TOML: &str = "agents/alacritty.toml";
    pub const AGENTS_ITERM2_VISUAL_JSON: &str = "agents/iterm2-visual.json";
    // Optional same-screen `Kiseki Agent` terminal profile artefacts (RFC-0007 §5.3)
    pub const AGENTS_WT_PROFILE_JSON: &str = "agents/wt-profile.json";
    pub const AGENTS_ITERM2_PROFILE_JSON: &str = "agents/iterm2-profile.json";
    pub const AGENTS_WEZTERM_LUA: &str = "agents/wezterm.lua";
    pub const AGENTS_KITTY_CONF: &str = "agents/kitty.conf";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_and_lookup_are_deterministic() {
        let mut map = ArtifactMap::new();
        map.insert("b.txt", "b").unwrap();
        map.insert("a.txt", "a").unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.paths(), vec!["a.txt", "b.txt"]);
        assert_eq!(map.get("a.txt"), Some("a"));
        assert!(map.contains("b.txt"));
        assert!(!map.contains("c.txt"));
        assert_eq!(map.to_json()["a.txt"], "a");
    }

    #[test]
    fn unsafe_paths_are_rejected() {
        for bad in [
            "",
            "/abs",
            "../escape",
            "a/../b",
            "a//b",
            "a\\b",
            "a b",
            "a;b",
            "a\nb",
        ] {
            assert!(ArtifactPath::new(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn nested_paths_are_accepted() {
        let path = ArtifactPath::new("shaders/active.glsl").unwrap();
        assert_eq!(path.as_str(), "shaders/active.glsl");
        assert_eq!(path.to_string(), "shaders/active.glsl");
    }
}
