//! Declarative prompt artefacts: Oh My Posh JSON and Starship TOML.
//!
//! ADR-012 is absolute here: the generated prompt config contains **zero**
//! `command` segments and zero `[custom.*]` blocks. A theme can only contribute
//! colours, static labels and glyphs, so switching themes can never execute
//! code on every shell prompt.

use std::fmt::Write as _;

use kiseki_schema::{PromptOverrides, PromptPreset, ResolvedTheme};
use kiseki_types::{Color, PromptPolicy, PromptToolchain, PromptToolchainConfig};
use serde_json::{json, Map, Value};

use crate::escape::{sanitize_text, toml_string};

/// Resolved colors for the prompt segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptColors {
    pub badge_bg: Color,
    pub badge_fg: Color,
    pub path_bg: Color,
    pub path_fg: Color,
    pub git_bg: Color,
    pub git_fg: Color,
    pub error: Color,
    pub muted: Color,
}

/// Derives prompt colors from L1/L5.
pub fn prompt_colors(theme: &ResolvedTheme) -> PromptColors {
    let segment = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.prompt.as_ref())
        .and_then(|prompt| prompt.segment_colors.as_ref());
    PromptColors {
        badge_bg: segment
            .and_then(|segment| segment.badge_bg)
            .unwrap_or(theme.palette.accents.primary),
        badge_fg: segment
            .and_then(|segment| segment.badge_fg)
            .unwrap_or(theme.palette.text.inverse),
        path_bg: segment
            .and_then(|segment| segment.path_bg)
            .unwrap_or(theme.palette.surfaces.surface0),
        path_fg: segment
            .and_then(|segment| segment.path_fg)
            .unwrap_or(theme.palette.text.primary),
        git_bg: segment
            .and_then(|segment| segment.git_bg)
            .unwrap_or(theme.palette.surfaces.mantle),
        git_fg: segment
            .and_then(|segment| segment.git_fg)
            .unwrap_or(theme.palette.accents.tertiary),
        error: theme.palette.semantic.error,
        muted: theme.palette.text.muted,
    }
}

fn prompt_overrides(theme: &ResolvedTheme) -> Option<&PromptOverrides> {
    theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.prompt.as_ref())
}

fn badge_text(theme: &ResolvedTheme) -> String {
    prompt_overrides(theme)
        .and_then(|prompt| prompt.badge_text.clone())
        .map(|value| sanitize_text(&value, 24))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| theme.id.slug().chars().take(2).collect())
}

fn ok_label(theme: &ResolvedTheme) -> String {
    prompt_overrides(theme)
        .and_then(|prompt| prompt.ok_label.clone())
        .map(|value| sanitize_text(&value, 32))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ok".to_string())
}

fn error_label(theme: &ResolvedTheme) -> String {
    prompt_overrides(theme)
        .and_then(|prompt| prompt.error_label.clone())
        .map(|value| sanitize_text(&value, 32))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "err".to_string())
}

fn prompt_symbol(theme: &ResolvedTheme) -> String {
    prompt_overrides(theme)
        .and_then(|prompt| prompt.prompt_symbol.clone())
        .map(|value| sanitize_text(&value, 4))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ">".to_string())
}

fn console_title(theme: &ResolvedTheme) -> String {
    // The fallback is the manifest `name`, which is pack-controlled: sanitise it
    // exactly like an authored prefix so Go template syntax (`{{ ... }}`) in the
    // name can never be evaluated by Oh My Posh.
    let prefix = prompt_overrides(theme)
        .and_then(|prompt| prompt.console_title_prefix.clone())
        .or_else(|| Some(theme.name.clone()))
        .map(|value| sanitize_text(&value, 24))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Kiseki".to_string());
    format!("{prefix} // {{{{ .Folder }}}}")
}

/// Semantic palette slot mapped onto a toolchain segment so every toolchain
/// harmonizes with the active theme instead of introducing discordant brand hues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolchainColorSlot {
    Primary,
    Secondary,
    Tertiary,
    Success,
    Warning,
    Info,
}

impl ToolchainColorSlot {
    const fn starship_name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Tertiary => "tertiary",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }

    fn omp_hex(self, theme: &ResolvedTheme) -> String {
        let p = &theme.palette;
        match self {
            Self::Primary => p.accents.primary.to_hex(),
            Self::Secondary => p.accents.secondary.to_hex(),
            Self::Tertiary => p.accents.tertiary.to_hex(),
            Self::Success => p.semantic.success.to_hex(),
            Self::Warning => p.semantic.warning.to_hex(),
            Self::Info => p.semantic.info.to_hex(),
        }
    }
}

fn toolchain_color_slot(preset: PromptPreset, tc: PromptToolchain) -> ToolchainColorSlot {
    match (preset, tc) {
        (PromptPreset::TacticalBar, PromptToolchain::Rust) => ToolchainColorSlot::Primary,
        (PromptPreset::CinematicLine | PromptPreset::PixelFrame, PromptToolchain::Go) => {
            ToolchainColorSlot::Primary
        }
        (_, PromptToolchain::Rust) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Bun) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Deno) => ToolchainColorSlot::Success,
        (_, PromptToolchain::Node) => ToolchainColorSlot::Success,
        (_, PromptToolchain::Uv) => ToolchainColorSlot::Primary,
        (_, PromptToolchain::Python) => ToolchainColorSlot::Success,
        (_, PromptToolchain::Go) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Java) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Kotlin) => ToolchainColorSlot::Tertiary,
        (_, PromptToolchain::Swift) => ToolchainColorSlot::Primary,
        (_, PromptToolchain::Ruby) => ToolchainColorSlot::Secondary,
        (_, PromptToolchain::Php) => ToolchainColorSlot::Tertiary,
        (_, PromptToolchain::Dotnet) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Elixir) => ToolchainColorSlot::Tertiary,
        (_, PromptToolchain::Zig) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Lua) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Dart) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Cmake) => ToolchainColorSlot::Secondary,
        (_, PromptToolchain::NixShell) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Docker) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Kubectl) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Terraform) => ToolchainColorSlot::Tertiary,
        (_, PromptToolchain::Aws) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Gcp) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Azure) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Helm) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Flutter) => ToolchainColorSlot::Info,
        (_, PromptToolchain::Gradle) => ToolchainColorSlot::Success,
        (_, PromptToolchain::Maven) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Npm) => ToolchainColorSlot::Secondary,
        (_, PromptToolchain::Pnpm) => ToolchainColorSlot::Warning,
        (_, PromptToolchain::Yarn) => ToolchainColorSlot::Info,
    }
}

/// Version body rendered by OMP language segments: prefers `Major.Minor` and
/// falls back to `.Full` when upstream doesn't split SemVer (e.g. macOS Ruby).
const OMP_SEMVER_BODY: &str =
    "{{ if .Major }}{{ .Major }}.{{ .Minor }}{{ else }}{{ .Full }}{{ end }}";

struct OmpToolchainSpec {
    omp_type: &'static str,
    alias: Option<&'static str>,
    label: String,
    guard: String,
    body: String,
    properties: Option<Value>,
}

fn omp_toolchain_spec(tc: PromptToolchain, enabled: &[PromptToolchain]) -> OmpToolchainSpec {
    let has = |target: PromptToolchain| enabled.contains(&target);
    let icon = tc.icon();

    let lang_props = |extensions: Option<&[&str]>| -> Option<Value> {
        let mut map = Map::new();
        map.insert("display_mode".to_string(), json!("files"));
        if let Some(exts) = extensions {
            map.insert("extensions".to_string(), json!(exts));
        }
        map.insert("fetch_version".to_string(), json!(true));
        Some(Value::Object(map))
    };

    match tc {
        PromptToolchain::Rust => OmpToolchainSpec {
            omp_type: "rust",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Bun => OmpToolchainSpec {
            omp_type: "bun",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["bun.lock", "bun.lockb", "bunfig.toml"])),
        },
        PromptToolchain::Deno => OmpToolchainSpec {
            omp_type: "deno",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["deno.json", "deno.jsonc", "deno.lock"])),
        },
        PromptToolchain::Node => {
            let guard = match (has(PromptToolchain::Bun), has(PromptToolchain::Deno)) {
                (true, true) => {
                    "and .Full (not (or (.Segments.Contains \"Bun\") (.Segments.Contains \"Deno\")))"
                }
                (true, false) => "and .Full (not (.Segments.Contains \"Bun\"))",
                (false, true) => "and .Full (not (.Segments.Contains \"Deno\"))",
                (false, false) => ".Full",
            };
            OmpToolchainSpec {
                omp_type: "node",
                alias: None,
                label: icon.to_string(),
                guard: guard.to_string(),
                body: OMP_SEMVER_BODY.to_string(),
                properties: lang_props(None),
            }
        }
        PromptToolchain::Uv => OmpToolchainSpec {
            omp_type: "python",
            alias: Some("Uv"),
            label: format!("{icon} uv"),
            guard: ".Full".to_string(),
            body: format!("{{{{ if .Venv }}}}{{{{ .Venv }}}} {{{{ end }}}}{OMP_SEMVER_BODY}"),
            properties: Some(json!({
                "display_mode": "files",
                "extensions": ["uv.lock"],
                "fetch_version": true,
                "fetch_virtual_env": true,
                "folders": [],
                "tooling": ["uv", "python", "python3", "py"]
            })),
        },
        PromptToolchain::Python => {
            let guard = if has(PromptToolchain::Uv) {
                "and .Full (not (.Segments.Contains \"Uv\"))"
            } else {
                ".Full"
            };
            OmpToolchainSpec {
                omp_type: "python",
                alias: None,
                label: icon.to_string(),
                guard: guard.to_string(),
                body: format!("{{{{ if .Venv }}}}{{{{ .Venv }}}} {{{{ end }}}}{OMP_SEMVER_BODY}"),
                properties: Some(json!({
                    "display_mode": "context",
                    "extensions": [
                        "*.py",
                        "*.ipynb",
                        "pyproject.toml",
                        "requirements.txt",
                        "Pipfile",
                        ".python-version",
                        "venv.bak"
                    ],
                    "fetch_version": true,
                    "fetch_virtual_env": true
                })),
            }
        }
        PromptToolchain::Go => OmpToolchainSpec {
            omp_type: "go",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Java => OmpToolchainSpec {
            omp_type: "java",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Kotlin => OmpToolchainSpec {
            omp_type: "kotlin",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Swift => OmpToolchainSpec {
            omp_type: "swift",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["*.swift", "*.SWIFT", "Package.swift", "Podfile"])),
        },
        PromptToolchain::Ruby => OmpToolchainSpec {
            omp_type: "ruby",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Php => OmpToolchainSpec {
            omp_type: "php",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Dotnet => OmpToolchainSpec {
            omp_type: "dotnet",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Elixir => OmpToolchainSpec {
            omp_type: "elixir",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Zig => OmpToolchainSpec {
            omp_type: "zig",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Lua => OmpToolchainSpec {
            omp_type: "lua",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Dart => {
            let guard = if has(PromptToolchain::Flutter) {
                "and .Full (not (.Segments.Contains \"Flutter\"))"
            } else {
                ".Full"
            };
            OmpToolchainSpec {
                omp_type: "dart",
                alias: None,
                label: icon.to_string(),
                guard: guard.to_string(),
                body: OMP_SEMVER_BODY.to_string(),
                properties: lang_props(None),
            }
        }
        PromptToolchain::Cmake => OmpToolchainSpec {
            omp_type: "cmake",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::NixShell => OmpToolchainSpec {
            omp_type: "nix-shell",
            alias: None,
            label: icon.to_string(),
            guard: ".Type".to_string(),
            body: "{{ .Type }}".to_string(),
            properties: None,
        },
        PromptToolchain::Docker => OmpToolchainSpec {
            omp_type: "docker",
            alias: None,
            label: icon.to_string(),
            guard: ".Context".to_string(),
            body: "{{ .Context }}".to_string(),
            properties: Some(json!({ "display_mode": "files" })),
        },
        PromptToolchain::Kubectl => OmpToolchainSpec {
            omp_type: "kubectl",
            alias: None,
            label: icon.to_string(),
            guard: ".Context".to_string(),
            body: "{{ .Context }}{{ if .Namespace }}/{{ .Namespace }}{{ end }}".to_string(),
            properties: None,
        },
        PromptToolchain::Terraform => OmpToolchainSpec {
            omp_type: "terraform",
            alias: None,
            label: icon.to_string(),
            guard: ".WorkspaceName".to_string(),
            body: "{{ .WorkspaceName }}".to_string(),
            properties: None,
        },
        PromptToolchain::Aws => OmpToolchainSpec {
            omp_type: "aws",
            alias: None,
            label: icon.to_string(),
            guard: ".Profile".to_string(),
            body: "{{ .Profile }}{{ if .Region }}@{{ .Region }}{{ end }}".to_string(),
            properties: None,
        },
        PromptToolchain::Gcp => OmpToolchainSpec {
            omp_type: "gcp",
            alias: None,
            label: icon.to_string(),
            guard: "or .Project .ActiveConfig".to_string(),
            body: "{{ if .Project }}{{ .Project }}{{ else }}{{ .ActiveConfig }}{{ end }}"
                .to_string(),
            properties: None,
        },
        PromptToolchain::Azure => OmpToolchainSpec {
            omp_type: "az",
            alias: None,
            label: icon.to_string(),
            guard: ".Name".to_string(),
            body: "{{ .Name }}".to_string(),
            properties: None,
        },
        PromptToolchain::Helm => OmpToolchainSpec {
            omp_type: "helm",
            alias: None,
            label: icon.to_string(),
            guard: ".Version".to_string(),
            body: "{{ .Version }}".to_string(),
            properties: None,
        },
        PromptToolchain::Flutter => OmpToolchainSpec {
            omp_type: "flutter",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Gradle => OmpToolchainSpec {
            omp_type: "gradle",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Maven => OmpToolchainSpec {
            omp_type: "mvn",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(None),
        },
        PromptToolchain::Npm => OmpToolchainSpec {
            omp_type: "npm",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["package-lock.json"])),
        },
        PromptToolchain::Pnpm => OmpToolchainSpec {
            omp_type: "pnpm",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["pnpm-lock.yaml", "pnpm-workspace.yaml"])),
        },
        PromptToolchain::Yarn => OmpToolchainSpec {
            omp_type: "yarn",
            alias: None,
            label: icon.to_string(),
            guard: ".Full".to_string(),
            body: OMP_SEMVER_BODY.to_string(),
            properties: lang_props(Some(&["yarn.lock"])),
        },
    }
}

fn omp_toolchain_segments(
    theme: &ResolvedTheme,
    preset: PromptPreset,
    toolchains: &PromptToolchainConfig,
) -> Vec<Value> {
    if preset == PromptPreset::Minimal {
        return Vec::new();
    }
    let p = &theme.palette;
    let canvas = p.surfaces.base.to_hex();
    let surface0 = p.surfaces.surface0.to_hex();
    let border = p.surfaces.surface2.to_hex();
    let tertiary = p.accents.tertiary.to_hex();

    let enabled = toolchains.resolve_render_order();
    enabled
        .iter()
        .map(|&tc| {
            let spec = omp_toolchain_spec(tc, &enabled);
            let fg_hex = toolchain_color_slot(preset, tc).omp_hex(theme);
            let (foreground, background, inner) = match preset {
                PromptPreset::TacticalBar => (
                    fg_hex.clone(),
                    surface0.clone(),
                    format!(
                        "<{canvas},transparent> </><{fg_hex}>┃</> {} {} ",
                        spec.label, spec.body
                    ),
                ),
                PromptPreset::ShrineRibbon => (
                    fg_hex,
                    surface0.clone(),
                    format!(
                        "<{canvas},transparent> </> {} {} ",
                        spec.label, spec.body
                    ),
                ),
                PromptPreset::CinematicLine => (
                    fg_hex,
                    "transparent".to_string(),
                    format!(" <{border}>·</> {} {}", spec.label, spec.body),
                ),
                PromptPreset::PixelFrame => (
                    fg_hex.clone(),
                    surface0.clone(),
                    format!(
                        "<{canvas},transparent> </><{fg_hex}>▌</> {} {} ",
                        spec.label, spec.body
                    ),
                ),
                PromptPreset::BubblePill => (
                    canvas.clone(),
                    tertiary.clone(),
                    format!(
                        "<{canvas},transparent> </><{tertiary},transparent>\u{e0b6}</> <b>{} {}</b> <{tertiary},transparent>\u{e0b4}</>",
                        spec.label, spec.body
                    ),
                ),
                PromptPreset::Minimal => unreachable!(),
            };
            let template = format!("{{{{ if {} }}}}{inner}{{{{ end }}}}", spec.guard);
            let mut obj = Map::new();
            if let Some(alias) = spec.alias {
                obj.insert("alias".to_string(), json!(alias));
            }
            obj.insert("background".to_string(), json!(background));
            obj.insert("foreground".to_string(), json!(foreground));
            if let Some(props) = spec.properties {
                obj.insert("properties".to_string(), props);
            }
            obj.insert("style".to_string(), json!("plain"));
            obj.insert("template".to_string(), json!(template));
            obj.insert("type".to_string(), json!(spec.omp_type));
            Value::Object(obj)
        })
        .collect()
}

/// Builds a complete, safe Oh My Posh v3 configuration using default toolchains.
pub fn omp_config(theme: &ResolvedTheme) -> Value {
    omp_config_with_toolchains(theme, &PromptToolchainConfig::default())
}

/// Builds a complete, safe Oh My Posh v3 configuration with explicit toolchain selection.
pub fn omp_config_with_toolchains(
    theme: &ResolvedTheme,
    toolchains: &PromptToolchainConfig,
) -> Value {
    let colors = prompt_colors(theme);
    let p = &theme.palette;
    let preset = prompt_overrides(theme)
        .and_then(|prompt| prompt.preset)
        .unwrap_or(PromptPreset::TacticalBar);
    let badge = badge_text(theme);
    let ok = ok_label(theme);
    let error = error_label(theme);
    let symbol = prompt_symbol(theme);

    let accent = p.accents.primary.to_hex();
    let accent2 = p.accents.secondary.to_hex();
    let tertiary = p.accents.tertiary.to_hex();
    let canvas = p.surfaces.base.to_hex();
    let surface0 = p.surfaces.surface0.to_hex();
    let border = p.surfaces.surface2.to_hex();
    let success = p.semantic.success.to_hex();
    let warning = p.semantic.warning.to_hex();
    let info = p.semantic.info.to_hex();
    let err_hex = colors.error.to_hex();
    let badge_bg = colors.badge_bg.to_hex();
    let badge_fg = colors.badge_fg.to_hex();
    let path_bg = colors.path_bg.to_hex();
    let path_fg = colors.path_fg.to_hex();
    let git_bg = colors.git_bg.to_hex();
    let git_fg = colors.git_fg.to_hex();
    let muted = colors.muted.to_hex();
    let secondary_text = p.text.secondary.to_hex();

    let toolchain_segments = omp_toolchain_segments(theme, preset, toolchains);

    let (mut left_segments, right_segments, status_template) = match preset {
        PromptPreset::TacticalBar => {
            let left = vec![
                json!({
                    "type": "text",
                    "style": "plain",
                    "foreground": badge_fg,
                    "background": badge_bg,
                    "template": format!("<{badge_bg},transparent>▛</> <b>{badge}</b> <{badge_bg},transparent>▟</>")
                }),
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": path_fg,
                    "background": path_bg,
                    "template": format!("<{canvas},transparent> </><{accent}>┃</> <{accent}>\u{f024b}</> <b>{{{{ .Path }}}}</b> "),
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": git_bg,
                    "template": format!(
                        "<{canvas},transparent> </><{accent2}>┃</> <b>\u{f418} {{{{ .HEAD }}}}</b>{{{{ if .BranchStatus }}}} <{info}>{{{{ .BranchStatus }}}}</>{{{{ end }}}}{{{{ if .Staging.Changed }}}} <{success}>{{{{ .Staging.String }}}}</>{{{{ end }}}}{{{{ if .Working.Changed }}}} <{warning}>{{{{ .Working.String }}}}</>{{{{ end }}}} "
                    ),
                    "properties": {
                        "branch_icon": "",
                        "branch_ahead_icon": "↑",
                        "branch_behind_icon": "↓",
                        "branch_identical_icon": "",
                        "branch_gone_icon": "×",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![
                json!({
                    "type": "executiontime",
                    "style": "plain",
                    "foreground": warning,
                    "background": surface0,
                    "template": format!("<{warning}>┃ \u{f13ab} {{{{ .FormattedMs }}}} </>"),
                    "properties": { "threshold": 1500, "style": "roundrock" }
                }),
                json!({
                    "type": "time",
                    "style": "plain",
                    "foreground": secondary_text,
                    "background": surface0,
                    "template": format!("<{canvas},transparent> </><{accent}>┃</> <{accent}>\u{f43a}</> {{{{ .CurrentDate | date .Format }}}} <{badge_bg},transparent>▜</>"),
                    "properties": { "time_format": "15:04" }
                }),
            ];
            let status = format!(
                "<{border}>┗━</>{{{{ if gt .Code 0 }}}}<{err_hex},transparent>▛</><{canvas},{err_hex}><b> {error} \u{00b7} {{{{ .Code }}}} </b></><{err_hex},transparent>▟</> <{err_hex}><b>{symbol}</b></>{{{{ else }}}}<{accent2}>{ok}</> <{accent}><b>{symbol}</b></>{{{{ end }}}}"
            );
            (left, right, status)
        }
        PromptPreset::ShrineRibbon => {
            let left = vec![
                json!({
                    "type": "text",
                    "style": "plain",
                    "foreground": badge_fg,
                    "background": badge_bg,
                    "template": format!("<{accent},transparent>「</><b> {badge} </b>")
                }),
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": path_fg,
                    "background": path_bg,
                    "template": format!(" <{accent}>\u{f024b}</> <b>{{{{ .Path }}}}</b> <{accent},transparent>」</>"),
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": git_bg,
                    "template": format!(
                        "<{accent2},transparent>·</><{canvas},transparent> </> <b>\u{f418} {{{{ .HEAD }}}}</b>{{{{ if .BranchStatus }}}} <{info}>{{{{ .BranchStatus }}}}</>{{{{ end }}}}{{{{ if .Staging.Changed }}}} <{success}>{{{{ .Staging.String }}}}</>{{{{ end }}}}{{{{ if .Working.Changed }}}} <{warning}>{{{{ .Working.String }}}}</>{{{{ end }}}} "
                    ),
                    "properties": {
                        "branch_icon": "",
                        "branch_ahead_icon": "↑",
                        "branch_behind_icon": "↓",
                        "branch_identical_icon": "",
                        "branch_gone_icon": "×",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![
                json!({
                    "type": "executiontime",
                    "style": "plain",
                    "foreground": warning,
                    "background": surface0,
                    "template": " \u{f13ab} {{ .FormattedMs }} ",
                    "properties": { "threshold": 1500, "style": "roundrock" }
                }),
                json!({
                    "type": "time",
                    "style": "plain",
                    "foreground": secondary_text,
                    "background": surface0,
                    "template": format!("<{accent2},transparent>「</> <{accent2}>\u{f43a}</> {{{{ .CurrentDate | date .Format }}}} <{accent2},transparent>」</>"),
                    "properties": { "time_format": "15:04" }
                }),
            ];
            let status = format!(
                "{{{{ if gt .Code 0 }}}}<{err_hex}>「<b>{error} \u{00b7} {{{{ .Code }}}}</b>」 <b>{symbol}</b></>{{{{ else }}}} <{accent2}>{ok}</> <{accent}><b>{symbol}</b></>{{{{ end }}}}"
            );
            (left, right, status)
        }
        PromptPreset::CinematicLine => {
            let left = vec![
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": path_fg,
                    "background": "transparent",
                    "template": format!("<{border}>╭─</> <{info}>{badge}</> <b>{{{{ .Path }}}}</b>"),
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": "transparent",
                    "template": format!(
                        " <{border}>·</> <b>\u{f418} {{{{ .HEAD }}}}</b>{{{{ if .BranchStatus }}}} <{accent}>{{{{ .BranchStatus }}}}</>{{{{ end }}}}{{{{ if .Staging.Changed }}}} <{success}>{{{{ .Staging.String }}}}</>{{{{ end }}}}{{{{ if .Working.Changed }}}} <{warning}>{{{{ .Working.String }}}}</>{{{{ end }}}}"
                    ),
                    "properties": {
                        "branch_icon": "",
                        "branch_ahead_icon": "↑",
                        "branch_behind_icon": "↓",
                        "branch_identical_icon": "",
                        "branch_gone_icon": "×",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![
                json!({
                    "type": "executiontime",
                    "style": "plain",
                    "foreground": warning,
                    "background": surface0,
                    "template": format!("<{surface0},transparent>\u{e0b6}</> <{warning}>\u{f13ab}</> {{{{ .FormattedMs }}}} <{surface0},transparent>\u{e0b4}</><{canvas},transparent> </>"),
                    "properties": { "threshold": 1500, "style": "roundrock" }
                }),
                json!({
                    "type": "time",
                    "style": "plain",
                    "foreground": secondary_text,
                    "background": surface0,
                    "template": format!("<{surface0},transparent>\u{e0b6}</> <{accent2}>\u{f43a}</> {{{{ .CurrentDate | date .Format }}}} <{surface0},transparent>\u{e0b4}</><{border},transparent>─╮</>"),
                    "properties": { "time_format": "15:04" }
                }),
            ];
            let status = format!(
                "<{border}>╰─</> {{{{ if gt .Code 0 }}}}<{err_hex}><b>{error} \u{00b7} {{{{ .Code }}}}</b> <b>{symbol}</b></>{{{{ else }}}}<{accent}><b>{symbol}</b></>{{{{ end }}}}"
            );
            (left, right, status)
        }
        PromptPreset::PixelFrame => {
            let left = vec![
                json!({
                    "type": "text",
                    "style": "plain",
                    "foreground": badge_fg,
                    "background": badge_bg,
                    "template": format!("<{border},transparent>┌─</><{badge_bg},transparent>░▒▓</><b> {badge} </b><{badge_bg},{path_bg}>▓░</>")
                }),
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": path_fg,
                    "background": path_bg,
                    "template": format!(" <{badge_bg}>\u{f024b}</> <b>{{{{ .Path }}}}</b> <{path_bg},transparent>▓▒░</>"),
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": git_bg,
                    "template": format!(
                        "<{canvas},transparent> </><{accent2}>▌</> <b>\u{f418} {{{{ .HEAD }}}}</b>{{{{ if .BranchStatus }}}} <{accent}>{{{{ .BranchStatus }}}}</>{{{{ end }}}}{{{{ if .Staging.Changed }}}} <{success}>{{{{ .Staging.String }}}}</>{{{{ end }}}}{{{{ if .Working.Changed }}}} <{warning}>{{{{ .Working.String }}}}</>{{{{ end }}}} "
                    ),
                    "properties": {
                        "branch_icon": "",
                        "branch_ahead_icon": "↑",
                        "branch_behind_icon": "↓",
                        "branch_identical_icon": "",
                        "branch_gone_icon": "×",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![
                json!({
                    "type": "executiontime",
                    "style": "plain",
                    "foreground": warning,
                    "background": surface0,
                    "template": format!("<{warning}>▌ \u{f13ab} {{{{ .FormattedMs }}}} </>"),
                    "properties": { "threshold": 1500, "style": "roundrock" }
                }),
                json!({
                    "type": "time",
                    "style": "plain",
                    "foreground": secondary_text,
                    "background": surface0,
                    "template": format!("<{canvas},transparent> </><{tertiary}>▌</> <{tertiary}>✦</> {{{{ .CurrentDate | date .Format }}}} <{border},transparent>─┐</>"),
                    "properties": { "time_format": "15:04" }
                }),
            ];
            let status = format!(
                "<{border}>└─</> {{{{ if gt .Code 0 }}}}<{err_hex},transparent>░▒▓</><{canvas},{err_hex}><b> {error} \u{00b7} {{{{ .Code }}}} </b></><{err_hex},transparent>▓▒░</> <{err_hex}><b>{symbol}</b></>{{{{ else }}}}<{accent2}>{ok}</> <{accent}><b>{symbol}</b></>{{{{ end }}}}"
            );
            (left, right, status)
        }
        PromptPreset::BubblePill => {
            let left = vec![
                json!({
                    "type": "text",
                    "style": "plain",
                    "foreground": badge_fg,
                    "background": badge_bg,
                    "template": format!("<{badge_bg},transparent>\u{e0b6}</> <b>{badge}</b> ")
                }),
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": path_fg,
                    "background": path_bg,
                    "template": format!("<{badge_bg},{path_bg}>\u{e0b0}</> <b>\u{f024b} {{{{ .Path }}}}</b> <{path_bg},transparent>\u{e0b4}</>"),
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": git_bg,
                    "template": format!(
                        "<{canvas},transparent> </><{git_bg},transparent>\u{e0b6}</> <b>\u{f418} {{{{ .HEAD }}}}</b>{{{{ if .BranchStatus }}}} {{{{ .BranchStatus }}}}{{{{ end }}}}{{{{ if .Working.Changed }}}} *{{{{ .Working.String }}}}{{{{ end }}}}{{{{ if .Staging.Changed }}}} +{{{{ .Staging.String }}}}{{{{ end }}}} <{git_bg},transparent>\u{e0b4}</>"
                    ),
                    "properties": {
                        "branch_icon": "",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![
                json!({
                    "type": "executiontime",
                    "style": "plain",
                    "foreground": canvas,
                    "background": warning,
                    "template": format!("<{warning},transparent>\u{e0b6}</> <b>\u{f13ab} {{{{ .FormattedMs }}}}</b> <{warning},transparent>\u{e0b4}</><{canvas},transparent> </>"),
                    "properties": { "threshold": 1500, "style": "roundrock" }
                }),
                json!({
                    "type": "time",
                    "style": "plain",
                    "foreground": secondary_text,
                    "background": surface0,
                    "template": format!("<{surface0},transparent>\u{e0b6}</> <{accent}>\u{f43a}</> {{{{ .CurrentDate | date .Format }}}} <{surface0},transparent>\u{e0b4}</>"),
                    "properties": { "time_format": "15:04" }
                }),
            ];
            let status = format!(
                "{{{{ if gt .Code 0 }}}}<{err_hex},transparent>\u{e0b6}</><{canvas},{err_hex}><b> {error} \u{00b7} {{{{ .Code }}}} </b></><{err_hex},transparent>\u{e0b4}</> <{err_hex}><b>{symbol}</b></>{{{{ else }}}}<{accent}><b>{symbol}</b></>{{{{ end }}}}"
            );
            (left, right, status)
        }
        PromptPreset::Minimal => {
            let left = vec![
                json!({
                    "type": "path",
                    "style": "plain",
                    "foreground": accent,
                    "background": "transparent",
                    "template": "<b>{{ .Path }}</b>",
                    "properties": {
                        "style": "agnoster_short",
                        "folder_separator_icon": "/",
                        "home_icon": "~",
                        "max_depth": 2
                    }
                }),
                json!({
                    "type": "git",
                    "style": "plain",
                    "foreground": git_fg,
                    "background": "transparent",
                    "template": format!(
                        " {{{{ .HEAD }}}}{{{{ if .Working.Changed }}}} <{warning}>*</>{{{{ end }}}}{{{{ if .Staging.Changed }}}} <{success}>+</>{{{{ end }}}}"
                    ),
                    "properties": {
                        "branch_icon": "",
                        "fetch_status": true,
                        "fetch_upstream_icon": false
                    }
                }),
            ];
            let right = vec![json!({
                "type": "time",
                "style": "plain",
                "foreground": muted,
                "background": "transparent",
                "template": "{{ .CurrentDate | date .Format }}",
                "properties": { "time_format": "15:04" }
            })];
            let status = format!(
                "{{{{ if gt .Code 0 }}}}<{err_hex}>{{{{ .Code }}}} {symbol}</>{{{{ else }}}}<{accent}>{symbol}</>{{{{ end }}}}"
            );
            (left, right, status)
        }
    };
    left_segments.extend(toolchain_segments);

    json!({
        "$schema": "https://raw.githubusercontent.com/JanDeDobbeleer/oh-my-posh/main/themes/schema.json",
        "version": 3,
        "final_space": true,
        "console_title_template": console_title(theme),
        "transient_prompt": {
            "foreground": muted,
            "background": "transparent",
            "template": format!("{symbol} ")
        },
        "blocks": [
            {
                "type": "prompt",
                "alignment": "left",
                "newline": true,
                "segments": left_segments
            },
            {
                "type": "prompt",
                "alignment": "right",
                "overflow": "hide",
                "segments": right_segments
            },
            {
                "type": "prompt",
                "alignment": "left",
                "newline": true,
                "segments": [
                    {
                        "type": "status",
                        "style": "plain",
                        "foreground": accent,
                        "background": "transparent",
                        "template": status_template,
                        "properties": {
                            "always_enabled": true
                        }
                    }
                ]
            }
        ],
        "secondary_prompt": {
            "foreground": muted,
            "background": "transparent",
            "template": format!("{symbol} ")
        }
    })
}

/// Palette-only fragment for users who keep their own Oh My Posh layout.
pub fn omp_palette_fragment(theme: &ResolvedTheme) -> Value {
    let colors = prompt_colors(theme);
    json!({
        "palette": {
            "list": {
                "kiseki_primary": theme.palette.accents.primary.to_hex(),
                "kiseki_secondary": theme.palette.accents.secondary.to_hex(),
                "kiseki_tertiary": theme.palette.accents.tertiary.to_hex(),
                "kiseki_surface": theme.palette.surfaces.surface0.to_hex(),
                "kiseki_canvas": theme.palette.surfaces.base.to_hex(),
                "kiseki_text": theme.palette.text.primary.to_hex(),
                "kiseki_muted": colors.muted.to_hex(),
                "kiseki_badge_bg": colors.badge_bg.to_hex(),
                "kiseki_badge_fg": colors.badge_fg.to_hex(),
                "kiseki_error": colors.error.to_hex()
            }
        }
    })
}

/// Escapes literal text placed inside Starship `[...](style)` format spans.
fn escape_starship_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '[' | ']' | '(' | ')' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Debug, Clone)]
struct StarshipModuleSpec {
    section: &'static str,
    label: String,
    color_slot: ToolchainColorSlot,
    value_expr: &'static str,
    is_python: bool,
    version_format: bool,
    extra_toml: Vec<String>,
}

fn starship_module_specs(
    preset: PromptPreset,
    toolchains: &PromptToolchainConfig,
) -> Vec<StarshipModuleSpec> {
    if preset == PromptPreset::Minimal {
        return Vec::new();
    }
    let enabled = toolchains.resolve_render_order();
    let has = |tc: PromptToolchain| enabled.contains(&tc);
    let has_uv = has(PromptToolchain::Uv);
    let has_python = has(PromptToolchain::Python);
    let mut python_emitted = false;
    let mut specs = Vec::new();

    for &tc in &enabled {
        let color_slot = toolchain_color_slot(preset, tc);
        let icon = tc.icon();
        match tc {
            PromptToolchain::Rust => specs.push(StarshipModuleSpec {
                section: "rust",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Bun => specs.push(StarshipModuleSpec {
                section: "bun",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Deno => specs.push(StarshipModuleSpec {
                section: "deno",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: vec![
                    "detect_files = [\"deno.json\", \"deno.jsonc\", \"deno.lock\"]".to_string(),
                ],
            }),
            PromptToolchain::Node => {
                let mut extra = Vec::new();
                // Starship natively excludes bun/deno files from `nodejs`.
                // Only override `detect_files` if the user explicitly disabled
                // bun or deno so Node remains available in those repos.
                if !has(PromptToolchain::Bun) || !has(PromptToolchain::Deno) {
                    let mut files = vec!["package.json", ".node-version", ".nvmrc"];
                    if has(PromptToolchain::Bun) {
                        files.extend(["!bunfig.toml", "!bun.lock", "!bun.lockb"]);
                    }
                    if has(PromptToolchain::Deno) {
                        files.extend(["!deno.json", "!deno.jsonc", "!deno.lock"]);
                    }
                    let quoted: Vec<String> = files.iter().map(|f| toml_string(f)).collect();
                    extra.push(format!("detect_files = [{}]", quoted.join(", ")));
                }
                specs.push(StarshipModuleSpec {
                    section: "nodejs",
                    label: icon.to_string(),
                    color_slot,
                    value_expr: "$version",
                    is_python: false,
                    version_format: true,
                    extra_toml: extra,
                });
            }
            PromptToolchain::Uv | PromptToolchain::Python => {
                if python_emitted {
                    continue;
                }
                python_emitted = true;
                let (label, slot, extra) = if has_uv && !has_python {
                    (
                        format!("{} uv", PromptToolchain::Uv.icon()),
                        toolchain_color_slot(preset, PromptToolchain::Uv),
                        vec![
                            "detect_extensions = []".to_string(),
                            "detect_files = [\"uv.lock\"]".to_string(),
                            "detect_folders = []".to_string(),
                            "detect_env_vars = []".to_string(),
                            "python_binary = [[\".venv/bin/python\"], [\"python3\"], [\"python\"]]"
                                .to_string(),
                        ],
                    )
                } else if has_uv {
                    (
                        PromptToolchain::Python.icon().to_string(),
                        toolchain_color_slot(preset, PromptToolchain::Python),
                        vec![
                            "detect_files = [\"uv.lock\", \"pyproject.toml\", \"requirements.txt\", \".python-version\", \"Pipfile\", \"tox.ini\", \"setup.py\", \"__init__.py\"]".to_string(),
                            "python_binary = [[\".venv/bin/python\"], [\"python3\"], [\"python\"]]".to_string(),
                        ],
                    )
                } else {
                    (
                        PromptToolchain::Python.icon().to_string(),
                        toolchain_color_slot(preset, PromptToolchain::Python),
                        Vec::new(),
                    )
                };
                specs.push(StarshipModuleSpec {
                    section: "python",
                    label,
                    color_slot: slot,
                    value_expr: "$version",
                    is_python: true,
                    version_format: true,
                    extra_toml: extra,
                });
            }
            PromptToolchain::Go => specs.push(StarshipModuleSpec {
                section: "golang",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Java => specs.push(StarshipModuleSpec {
                section: "java",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Kotlin => specs.push(StarshipModuleSpec {
                section: "kotlin",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Swift => specs.push(StarshipModuleSpec {
                section: "swift",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Ruby => specs.push(StarshipModuleSpec {
                section: "ruby",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Php => specs.push(StarshipModuleSpec {
                section: "php",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Dotnet => specs.push(StarshipModuleSpec {
                section: "dotnet",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Elixir => specs.push(StarshipModuleSpec {
                section: "elixir",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Zig => specs.push(StarshipModuleSpec {
                section: "zig",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Lua => specs.push(StarshipModuleSpec {
                section: "lua",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Dart => specs.push(StarshipModuleSpec {
                section: "dart",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Cmake => specs.push(StarshipModuleSpec {
                section: "cmake",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::NixShell => specs.push(StarshipModuleSpec {
                section: "nix_shell",
                label: icon.to_string(),
                color_slot,
                value_expr: "$state",
                is_python: false,
                version_format: false,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Docker => specs.push(StarshipModuleSpec {
                section: "docker_context",
                label: icon.to_string(),
                color_slot,
                value_expr: "$context",
                is_python: false,
                version_format: false,
                extra_toml: vec!["only_with_files = true".to_string()],
            }),
            PromptToolchain::Kubectl => specs.push(StarshipModuleSpec {
                section: "kubernetes",
                label: icon.to_string(),
                color_slot,
                value_expr: "$context(/$namespace)",
                is_python: false,
                version_format: false,
                extra_toml: vec!["disabled = false".to_string()],
            }),
            PromptToolchain::Terraform => specs.push(StarshipModuleSpec {
                section: "terraform",
                label: icon.to_string(),
                color_slot,
                value_expr: "$workspace",
                is_python: false,
                version_format: false,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Aws => specs.push(StarshipModuleSpec {
                section: "aws",
                label: icon.to_string(),
                color_slot,
                value_expr: "$profile(@$region)",
                is_python: false,
                version_format: false,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Gcp => specs.push(StarshipModuleSpec {
                section: "gcloud",
                label: icon.to_string(),
                color_slot,
                value_expr: "$project",
                is_python: false,
                version_format: false,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Azure => specs.push(StarshipModuleSpec {
                section: "azure",
                label: icon.to_string(),
                color_slot,
                value_expr: "$subscription",
                is_python: false,
                version_format: false,
                extra_toml: vec!["disabled = false".to_string()],
            }),
            PromptToolchain::Helm => specs.push(StarshipModuleSpec {
                section: "helm",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Gradle => specs.push(StarshipModuleSpec {
                section: "gradle",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            PromptToolchain::Maven => specs.push(StarshipModuleSpec {
                section: "maven",
                label: icon.to_string(),
                color_slot,
                value_expr: "$version",
                is_python: false,
                version_format: true,
                extra_toml: Vec::new(),
            }),
            // OMP-only modules have no built-in Starship counterpart (ADR-012 forbids `[custom.*]`).
            PromptToolchain::Flutter
            | PromptToolchain::Npm
            | PromptToolchain::Pnpm
            | PromptToolchain::Yarn => {}
        }
    }

    specs
}

/// Renders the Starship palette file using default toolchains.
///
/// `managed` adds full preset-aligned layout and style bindings (matching all
/// six `PromptPreset` skeletons emitted for Oh My Posh, with zero `[custom.*]`
/// executable modules); `false` emits only the palette table so a user's own
/// `starship.toml` can reference it without losing their layout.
pub fn starship_config(theme: &ResolvedTheme, managed: bool) -> String {
    starship_config_with_toolchains(theme, managed, &PromptToolchainConfig::default())
}

/// Renders the Starship palette file with explicit toolchain selection.
pub fn starship_config_with_toolchains(
    theme: &ResolvedTheme,
    managed: bool,
    toolchains: &PromptToolchainConfig,
) -> String {
    let palette = &theme.palette;
    let colors = prompt_colors(theme);
    let preset = prompt_overrides(theme)
        .and_then(|prompt| prompt.preset)
        .unwrap_or(PromptPreset::TacticalBar);
    let badge = escape_starship_text(&badge_text(theme));
    let ok = escape_starship_text(&ok_label(theme));
    let error = escape_starship_text(&error_label(theme));
    let symbol = escape_starship_text(&prompt_symbol(theme));

    let module_specs = if managed {
        starship_module_specs(preset, toolchains)
    } else {
        Vec::new()
    };
    let module_vars: String = module_specs
        .iter()
        .map(|spec| format!("${}", spec.section))
        .collect();

    let mut out = String::with_capacity(4096);
    out.push_str("# === Auto-generated by Kiseki Terminal (DO NOT EDIT) ===\n");
    let _ = writeln!(out, "# theme: {} | profile: {}\n", theme.id, theme.profile);
    out.push_str("palette = \"kiseki\"\n");

    // Top-level `format` / `right_format` must appear before the first `[table]` header.
    if managed {
        let (format, right_format) = match preset {
            PromptPreset::TacticalBar => (
                format!(
                    "[▛](badge_bg)[ {badge} ](bold badge_fg bg:badge_bg)[▟](badge_bg)$directory( [┃](secondary bg:git_bg)$git_branch$git_status){module_vars}$line_break[┗━](border)$status$character"
                ),
                "$cmd_duration$time".to_string(),
            ),
            PromptPreset::ShrineRibbon => (
                format!(
                    "[「](primary)[ {badge} ](bold badge_fg bg:badge_bg)$directory([·](secondary) $git_branch$git_status){module_vars}$line_break$status$character"
                ),
                "$cmd_duration[「](secondary)$time[」](secondary)".to_string(),
            ),
            PromptPreset::CinematicLine => (
                format!(
                    "[╭─](border) [{badge}](info) $directory$git_branch$git_status{module_vars}$line_break[╰─](border) $status$character"
                ),
                "$cmd_duration$time[─╮](border)".to_string(),
            ),
            PromptPreset::PixelFrame => (
                format!(
                    "[┌─](border)[░▒▓](badge_bg)[ {badge} ](bold badge_fg bg:badge_bg)[▓░](badge_bg bg:path_bg)$directory( [▌](secondary bg:git_bg)$git_branch$git_status){module_vars}$line_break[└─](border) $status$character"
                ),
                "$cmd_duration[▌](tertiary bg:surface)[ ✦ ](tertiary bg:surface)$time[─┐](border)".to_string(),
            ),
            PromptPreset::BubblePill => {
                let pill_group = if module_vars.is_empty() {
                    String::new()
                } else {
                    format!("([ \u{e0b6}](tertiary){module_vars}[\u{e0b4}](tertiary))")
                };
                (
                    format!(
                        "[\u{e0b6}](badge_bg)[ {badge} ](bold badge_fg bg:badge_bg)[\u{e0b0}](badge_bg bg:path_bg)$directory([ \u{e0b6}](git_bg)$git_branch$git_status[\u{e0b4}](git_bg)){pill_group}$line_break$status$character"
                    ),
                    "$cmd_duration$time".to_string(),
                )
            }
            PromptPreset::Minimal => (
                "$directory$git_branch$git_status$line_break$status$character".to_string(),
                "$time".to_string(),
            ),
        };
        let _ = writeln!(out, "format = {}", toml_string(&format));
        let _ = writeln!(out, "right_format = {}", toml_string(&right_format));
    }

    out.push_str("\n[palettes.kiseki]\n");
    for (name, color) in [
        ("primary", palette.accents.primary),
        ("secondary", palette.accents.secondary),
        ("tertiary", palette.accents.tertiary),
        ("canvas", palette.surfaces.base),
        ("surface", palette.surfaces.surface0),
        ("mantle", palette.surfaces.mantle),
        ("crust", palette.surfaces.crust),
        ("border", palette.surfaces.surface2),
        ("text", palette.text.primary),
        ("text_secondary", palette.text.secondary),
        ("muted", palette.text.muted),
        ("success", palette.semantic.success),
        ("warning", palette.semantic.warning),
        ("error", palette.semantic.error),
        ("info", palette.semantic.info),
        ("badge_bg", colors.badge_bg),
        ("badge_fg", colors.badge_fg),
        ("path_bg", colors.path_bg),
        ("path_fg", colors.path_fg),
        ("git_bg", colors.git_bg),
        ("git_fg", colors.git_fg),
    ] {
        let _ = writeln!(out, "{name} = \"{color}\"");
    }

    if managed {
        let git_status_boxed = |ahead_color: &str| {
            format!(
                "([$ahead_behind ]({ahead_color} bg:git_bg))([$staged ](success bg:git_bg))([$modified ](warning bg:git_bg))([$deleted ](error bg:git_bg))([$renamed ](info bg:git_bg))([$conflicted ](bold error bg:git_bg))([$untracked ](muted bg:git_bg))([$stashed ](secondary bg:git_bg))"
            )
        };
        let (
            success_symbol,
            error_symbol,
            dir_style,
            dir_fmt,
            git_style,
            git_fmt,
            git_status_fmt,
            status_fmt,
            duration_fmt,
            time_style,
            time_fmt,
        ) = match preset {
            PromptPreset::TacticalBar => (
                format!("[{ok}](secondary) [{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold path_fg bg:path_bg",
                " [┃](primary bg:path_bg)[ \u{f024b} ](primary bg:path_bg)[$path ]($style)([$read_only ](error bg:path_bg))",
                "bold git_fg bg:git_bg",
                "[ \u{f418} $branch ]($style)",
                git_status_boxed("info"),
                format!(
                    "[▛](error)[ {error} \u{00b7} $status ](bold canvas bg:error)[▟](error) "
                ),
                "[┃ \u{f13ab} $duration ](warning bg:surface)",
                "text_secondary bg:surface",
                " [┃](primary bg:surface)[ \u{f43a} ](primary bg:surface)[$time ]($style)[▜](badge_bg)",
            ),
            PromptPreset::ShrineRibbon => (
                format!(" [{ok}](secondary) [{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold path_fg bg:path_bg",
                "[ \u{f024b} ](primary bg:path_bg)[$path ]($style)([$read_only ](error bg:path_bg))[」](primary)",
                "bold git_fg bg:git_bg",
                "[ \u{f418} $branch ]($style)",
                git_status_boxed("info"),
                format!("[「](error)[{error} \u{00b7} $status](bold error)[」](error) "),
                "[ \u{f13ab} $duration ](warning bg:surface)",
                "text_secondary bg:surface",
                "[ \u{f43a} ](secondary bg:surface)[$time ]($style)",
            ),
            PromptPreset::CinematicLine => (
                format!("[{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold path_fg",
                "[$path]($style)([$read_only](error))",
                "bold git_fg",
                " [·](border) [\u{f418} $branch]($style)",
                "( [$ahead_behind](primary))( [$staged](success))( [$modified](warning))( [$deleted](error))( [$renamed](info))( [$conflicted](bold error))( [$untracked](muted))( [$stashed](secondary))".to_string(),
                format!("[{error} \u{00b7} $status ](bold error)"),
                "[\u{e0b6}](surface)[ \u{f13ab} $duration ](warning bg:surface)[\u{e0b4}](surface) ",
                "text_secondary bg:surface",
                "[\u{e0b6}](surface)[ \u{f43a} ](secondary bg:surface)[$time ]($style)[\u{e0b4}](surface)",
            ),
            PromptPreset::PixelFrame => (
                format!("[{ok}](secondary) [{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold path_fg bg:path_bg",
                "[ \u{f024b} ](badge_bg bg:path_bg)[$path ]($style)([$read_only ](error bg:path_bg))[▓▒░](path_bg)",
                "bold git_fg bg:git_bg",
                "[ \u{f418} $branch ]($style)",
                git_status_boxed("primary"),
                format!(
                    "[░▒▓](error)[ {error} \u{00b7} $status ](bold canvas bg:error)[▓▒░](error) "
                ),
                "[▌ \u{f13ab} $duration ](warning bg:surface) ",
                "text_secondary bg:surface",
                "[$time ]($style)",
            ),
            PromptPreset::BubblePill => (
                format!("[{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold path_fg bg:path_bg",
                "[ \u{f024b} $path ]($style)[\u{e0b4}](path_bg)",
                "bold git_fg bg:git_bg",
                "[ \u{f418} $branch ]($style)",
                "([$all_status$ahead_behind ](bold git_fg bg:git_bg))".to_string(),
                format!("[\u{e0b6}](error)[ {error} \u{00b7} $status ](bold canvas bg:error)[\u{e0b4}](error) "),
                "[\u{e0b6}](warning)[ \u{f13ab} $duration ](bold canvas bg:warning)[\u{e0b4}](warning) ",
                "text_secondary bg:surface",
                "[\u{e0b6}](surface)[ \u{f43a} $time ]($style)[\u{e0b4}](surface)",
            ),
            PromptPreset::Minimal => (
                format!("[{symbol}](bold primary)"),
                format!("[{symbol}](bold error)"),
                "bold primary",
                "[$path]($style)",
                "git_fg",
                " [$branch]($style)",
                "([*$modified](warning) )([+$staged](success) )".to_string(),
                "[$status ](bold error)".to_string(),
                "[$duration ](warning)",
                "muted",
                "[$time]($style)",
            ),
        };

        out.push('\n');
        out.push_str("[character]\n");
        out.push_str(&format!(
            "success_symbol = {}\n",
            toml_string(&success_symbol)
        ));
        out.push_str(&format!("error_symbol = {}\n", toml_string(&error_symbol)));
        out.push_str("vimcmd_symbol = \"[<](bold muted)\"\n");

        out.push_str("\n[directory]\n");
        out.push_str(&format!("style = {}\n", toml_string(dir_style)));
        out.push_str(&format!("format = {}\n", toml_string(dir_fmt)));
        out.push_str("truncation_length = 2\n");
        if matches!(
            preset,
            PromptPreset::TacticalBar
                | PromptPreset::ShrineRibbon
                | PromptPreset::CinematicLine
                | PromptPreset::PixelFrame
        ) {
            out.push_str("truncation_symbol = \"…/\"\n");
            out.push_str("read_only = \" \u{f033e}\"\n");
        }

        out.push_str("\n[git_branch]\n");
        out.push_str(&format!("style = {}\n", toml_string(git_style)));
        out.push_str(&format!("format = {}\n", toml_string(git_fmt)));
        out.push_str("symbol = \"\"\n");

        out.push_str("\n[git_status]\n");
        out.push_str("style = \"warning\"\n");
        out.push_str(&format!("format = {}\n", toml_string(&git_status_fmt)));
        if matches!(
            preset,
            PromptPreset::TacticalBar
                | PromptPreset::ShrineRibbon
                | PromptPreset::CinematicLine
                | PromptPreset::PixelFrame
        ) {
            out.push_str("ahead = \"↑${count}\"\n");
            out.push_str("behind = \"↓${count}\"\n");
            out.push_str("diverged = \"↕↑${ahead_count}↓${behind_count}\"\n");
            out.push_str("conflicted = \"=${count}\"\n");
            out.push_str("staged = \"+${count}\"\n");
            out.push_str("modified = \"!${count}\"\n");
            out.push_str("renamed = \"»${count}\"\n");
            out.push_str("deleted = \"×${count}\"\n");
            out.push_str("untracked = \"?${count}\"\n");
            out.push_str("stashed = \"*${count}\"\n");
        }

        for spec in &module_specs {
            let color_name = spec.color_slot.starship_name();
            let label = &spec.label;
            let val = spec.value_expr;
            let fmt = match preset {
                PromptPreset::Minimal => String::new(),
                PromptPreset::BubblePill => {
                    if spec.is_python {
                        format!(
                            "[ {label} ](bold canvas bg:tertiary)([$virtualenv ](bold canvas bg:tertiary))[{val} ](bold canvas bg:tertiary)"
                        )
                    } else {
                        format!("[ {label} {val} ](bold canvas bg:tertiary)")
                    }
                }
                PromptPreset::TacticalBar => {
                    let style = format!("{color_name} bg:surface");
                    if spec.is_python {
                        format!(
                            " [┃]({style})[ {label} ]({style})([$virtualenv ]({style}))[{val} ]({style})"
                        )
                    } else {
                        format!(" [┃]({style})[ {label} {val} ]({style})")
                    }
                }
                PromptPreset::ShrineRibbon => {
                    let style = format!("{color_name} bg:surface");
                    if spec.is_python {
                        format!(" [ {label} ]({style})([$virtualenv ]({style}))[{val} ]({style})")
                    } else {
                        format!(" [ {label} {val} ]({style})")
                    }
                }
                PromptPreset::CinematicLine => {
                    if spec.is_python {
                        format!(
                            " [·](border) [{label} ]({color_name})([$virtualenv ]({color_name}))[{val}]({color_name})"
                        )
                    } else {
                        format!(" [·](border) [{label} {val}]({color_name})")
                    }
                }
                PromptPreset::PixelFrame => {
                    let style = format!("{color_name} bg:surface");
                    if spec.is_python {
                        format!(
                            " [▌]({style})[ {label} ]({style})([$virtualenv ]({style}))[{val} ]({style})"
                        )
                    } else {
                        format!(" [▌]({style})[ {label} {val} ]({style})")
                    }
                }
            };
            let _ = writeln!(out, "\n[{}]", spec.section);
            let _ = writeln!(out, "format = {}", toml_string(&fmt));
            if spec.version_format {
                out.push_str("version_format = \"${major}.${minor}\"\n");
            }
            for extra_line in &spec.extra_toml {
                let _ = writeln!(out, "{extra_line}");
            }
        }

        out.push_str("\n[cmd_duration]\n");
        out.push_str("min_time = 1500\n");
        out.push_str(&format!("format = {}\n", toml_string(duration_fmt)));

        out.push_str("\n[status]\n");
        out.push_str("disabled = false\n");
        out.push_str("style = \"bold error\"\n");
        out.push_str(&format!("format = {}\n", toml_string(&status_fmt)));

        out.push_str("\n[time]\n");
        out.push_str("disabled = false\n");
        out.push_str("time_format = \"%H:%M\"\n");
        out.push_str(&format!("style = {}\n", toml_string(time_style)));
        out.push_str(&format!("format = {}\n", toml_string(time_fmt)));
    }

    out
}

/// True when the generated OMP config is free of executable segments.
pub fn omp_is_declarative(value: &Value) -> bool {
    fn walk(value: &Value) -> bool {
        match value {
            Value::Object(map) => {
                if map.contains_key("command") {
                    return false;
                }
                if map
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind == "command")
                {
                    return false;
                }
                map.values().all(walk)
            }
            Value::Array(items) => items.iter().all(walk),
            _ => true,
        }
    }
    walk(value)
}

/// Prompt artefacts for a policy using default toolchains. Returns `(path, content)` pairs.
pub fn artifacts(theme: &ResolvedTheme, policy: PromptPolicy) -> Vec<(&'static str, String)> {
    artifacts_with_toolchains(theme, policy, &PromptToolchainConfig::default())
}

/// Prompt artefacts for a policy and explicit toolchain config.
pub fn artifacts_with_toolchains(
    theme: &ResolvedTheme,
    policy: PromptPolicy,
    toolchains: &PromptToolchainConfig,
) -> Vec<(&'static str, String)> {
    match policy {
        PromptPolicy::Disabled => Vec::new(),
        PromptPolicy::PaletteOnly => vec![
            (
                crate::artifact::names::STARSHIP_PALETTE,
                starship_config_with_toolchains(theme, false, toolchains),
            ),
            (
                crate::artifact::names::PROMPT_OMP_PALETTE,
                serde_json::to_string_pretty(&omp_palette_fragment(theme))
                    .expect("prompt palette fragment is serializable"),
            ),
        ],
        PromptPolicy::ManagedTemplate => vec![
            (
                crate::artifact::names::PROMPT_OMP,
                serde_json::to_string_pretty(&omp_config_with_toolchains(theme, toolchains))
                    .expect("OMP config is serializable"),
            ),
            (
                crate::artifact::names::STARSHIP_PALETTE,
                starship_config_with_toolchains(theme, true, toolchains),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_types::{PromptToolchainPreset, RenderingProfile};

    fn theme() -> ResolvedTheme {
        let pack = ThemePack {
            manifest: serde_json::from_str(include_str!("../../../themes/nerv-eva/manifest.json"))
                .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        };
        ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced)
    }

    #[test]
    fn omp_config_is_declarative_and_contains_no_command_segment() {
        let config = omp_config(&theme());
        assert!(omp_is_declarative(&config), "{config}");
        let text = config.to_string();
        assert!(!text.contains("\"command\""));
        assert!(!text.contains("\"type\":\"command\""));
        assert_eq!(config["version"], 3);
        assert_eq!(config["blocks"][0]["type"], "prompt");
        let blocks = config["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1]["alignment"], "right");
        assert_eq!(blocks[1]["overflow"], "hide");
        let segments = blocks[0]["segments"].as_array().unwrap();
        // text + path + git + 19 default toolchains (Tier 1 + Tier 2)
        assert_eq!(segments.len(), 3 + 19);
        for block in blocks {
            for segment in block["segments"].as_array().unwrap() {
                assert_ne!(segment["type"], "command");
                // Every OMP segment style must be a valid rendering style.
                assert_eq!(segment["style"], "plain");
            }
        }
    }

    #[test]
    fn omp_includes_bun_uv_and_deduplicates_node_and_python() {
        let config = omp_config(&theme());
        let segments = config["blocks"][0]["segments"].as_array().unwrap();
        let types: Vec<(&str, Option<&str>)> = segments
            .iter()
            .map(|s| (s["type"].as_str().unwrap(), s["alias"].as_str()))
            .collect();

        let bun_idx = types.iter().position(|&(t, _)| t == "bun").unwrap();
        let deno_idx = types.iter().position(|&(t, _)| t == "deno").unwrap();
        let node_idx = types.iter().position(|&(t, _)| t == "node").unwrap();
        assert!(bun_idx < node_idx);
        assert!(deno_idx < node_idx);

        let node_tmpl = segments[node_idx]["template"].as_str().unwrap();
        assert!(
            node_tmpl.contains(".Segments.Contains \"Bun\""),
            "{node_tmpl}"
        );
        assert!(
            node_tmpl.contains(".Segments.Contains \"Deno\""),
            "{node_tmpl}"
        );

        let uv_idx = types
            .iter()
            .position(|&(t, a)| t == "python" && a == Some("Uv"))
            .unwrap();
        let py_idx = types
            .iter()
            .position(|&(t, a)| t == "python" && a.is_none())
            .unwrap();
        assert!(uv_idx < py_idx);

        let py_tmpl = segments[py_idx]["template"].as_str().unwrap();
        assert!(py_tmpl.contains(".Segments.Contains \"Uv\""), "{py_tmpl}");
    }

    #[test]
    fn tier3_all_toolchains_compile_cleanly_for_both_engines() {
        let all = PromptToolchainConfig {
            preset: PromptToolchainPreset::All,
            ..Default::default()
        };
        let omp = omp_config_with_toolchains(&theme(), &all);
        assert!(omp_is_declarative(&omp));
        let segments = omp["blocks"][0]["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 3 + PromptToolchain::ALL.len());
        let flutter_idx = segments
            .iter()
            .position(|s| s["type"] == "flutter")
            .unwrap();
        let dart_idx = segments.iter().position(|s| s["type"] == "dart").unwrap();
        assert!(flutter_idx < dart_idx);
        assert!(segments[dart_idx]["template"]
            .as_str()
            .unwrap()
            .contains(".Segments.Contains \"Flutter\""));

        let starship = starship_config_with_toolchains(&theme(), true, &all);
        let parsed: toml::Value = toml::from_str(&starship).expect("valid TOML for all tier3");
        assert!(parsed.get("custom").is_none());
        assert!(parsed.get("bun").is_some());
        assert!(parsed.get("docker_context").is_some());
        assert!(parsed.get("kubernetes").is_some());
        assert_eq!(parsed["kubernetes"]["disabled"].as_bool(), Some(false));
        assert_eq!(parsed["azure"]["disabled"].as_bool(), Some(false));
    }

    #[test]
    fn omp_uses_theme_labels_and_colors() {
        let config = omp_config(&theme());
        let text = config.to_string();
        assert!(text.contains("02"), "{text}");
        assert!(text.contains("[弐号機]"));
        assert!(text.contains("[精神汚染]"));
        assert!(text.contains("#D8262E"), "{text}");
        assert!(text.contains("UNIT-02 // {{ .Folder }}"));
    }

    #[test]
    fn manifest_name_cannot_inject_a_go_template() {
        for name in [
            "{{ .Env.SECRET }}",
            "{{ exec \"rm -rf ~\" }}",
            "A; rm -rf ~",
        ] {
            let mut theme = theme();
            theme.name = name.to_string();
            // Exercise the *fallback* path: no authored console-title prefix.
            if let Some(prompt) = theme
                .overrides
                .as_mut()
                .and_then(|overrides| overrides.prompt.as_mut())
            {
                prompt.console_title_prefix = None;
            }
            let config = omp_config(&theme);
            let title = config["console_title_template"].as_str().unwrap();
            let prefix = title
                .strip_suffix(" // {{ .Folder }}")
                .unwrap_or_else(|| panic!("unexpected title shape {title:?}"));
            // The manifest-supplied part is inert literal text.
            assert!(!prefix.contains('{'), "{title}");
            assert!(!prefix.contains('}'), "{title}");
            assert!(!prefix.contains('$'), "{title}");
            assert!(!prefix.contains(';'), "{title}");
            assert!(!prefix.trim().is_empty(), "{title}");
            assert!(omp_is_declarative(&config));
        }
        // A name that sanitises to nothing falls back to a stable title.
        let mut theme = theme();
        theme.name = "{{}}".to_string();
        if let Some(prompt) = theme
            .overrides
            .as_mut()
            .and_then(|overrides| overrides.prompt.as_mut())
        {
            prompt.console_title_prefix = None;
        }
        assert_eq!(
            omp_config(&theme)["console_title_template"],
            "Kiseki // {{ .Folder }}"
        );
    }

    #[test]
    fn hostile_labels_cannot_break_the_template() {
        let mut theme = theme();
        let overrides = theme.overrides.as_mut().unwrap();
        let prompt = overrides.prompt.get_or_insert_with(Default::default);
        prompt.badge_text = Some("$({ evil })".to_string());
        prompt.ok_label = Some("{{ .Env.SECRET }}".to_string());
        prompt.console_title_prefix = Some("A; rm -rf ~".to_string());
        let config = omp_config(&theme);
        let text = config.to_string();
        // Braces and `$` are stripped, so the payload is inert literal text
        // rather than a Go template expression.
        // The only template expressions left are the ones Kiseki itself
        // authored (`{{ .Path }}`, `{{ .Folder }}`, ...).
        assert!(!text.contains("{{ .Env"));
        assert!(!text.contains("{{ .Env.SECRET }}"));
        assert!(!text.contains("$("));
        // The hostile console-title prefix survives only as inert literal
        // text: `;` and template braces were stripped.
        assert!(!text.contains("A; rm"));
        assert!(text.contains(".Env.SECRET"));
        assert!(omp_is_declarative(&config));
    }

    #[test]
    fn starship_managed_and_palette_only_differ() {
        let managed = starship_config(&theme(), true);
        let palette_only = starship_config(&theme(), false);
        assert!(managed.contains("[palettes.kiseki]"));
        assert!(managed.contains("[character]"));
        assert!(managed.contains("[directory]"));
        assert!(managed.contains("[git_branch]"));
        assert!(managed.contains("[bun]"));
        assert!(managed.contains("uv.lock"));
        assert!(!managed.contains("[custom."));
        assert!(palette_only.contains("[palettes.kiseki]"));
        assert!(!palette_only.contains("[custom."));
        assert!(!palette_only.contains("[character]"));
        assert!(palette_only.contains("primary = \"#F06A22\""));
    }

    #[test]
    fn starship_toml_is_parseable() {
        for managed in [true, false] {
            let content = starship_config(&theme(), managed);
            let parsed: toml::Value = toml::from_str(&content).expect("valid TOML");
            assert!(parsed.get("palettes").is_some());
            assert!(parsed.get("custom").is_none());
        }
    }

    #[test]
    fn palette_only_fragment_has_no_blocks() {
        let fragment = omp_palette_fragment(&theme());
        assert!(fragment.get("blocks").is_none());
        assert!(fragment["palette"]["list"]["kiseki_primary"].is_string());
        assert!(omp_is_declarative(&fragment));
    }

    #[test]
    fn every_starship_preset_is_declarative_and_distinct() {
        let mut rendered = Vec::new();
        for (preset, marker) in [
            (PromptPreset::TacticalBar, "▛"),
            (PromptPreset::ShrineRibbon, "「"),
            (PromptPreset::CinematicLine, "╭─"),
            (PromptPreset::PixelFrame, "░▒▓"),
            (PromptPreset::BubblePill, "\u{e0b6}"),
            (PromptPreset::Minimal, "$directory$git_branch"),
        ] {
            let mut t = theme();
            t.overrides
                .as_mut()
                .unwrap()
                .prompt
                .get_or_insert_with(Default::default)
                .preset = Some(preset);
            let content = starship_config(&t, true);
            let parsed: toml::Value = toml::from_str(&content)
                .unwrap_or_else(|err| panic!("{preset:?} produced invalid TOML: {err}\n{content}"));
            assert!(
                parsed.get("custom").is_none(),
                "{preset:?} must not emit [custom.*]"
            );
            assert!(
                parsed.get("format").is_some(),
                "{preset:?} missing top-level format"
            );
            assert!(
                parsed.get("palettes").is_some(),
                "{preset:?} missing palettes"
            );
            assert!(
                content.contains(marker),
                "{preset:?} expected marker {marker:?} in\n{content}"
            );
            rendered.push(content);
        }
        // Every preset produces a distinct Starship layout.
        let unique: std::collections::BTreeSet<&String> = rendered.iter().collect();
        assert_eq!(unique.len(), rendered.len());
    }

    #[test]
    fn every_prompt_preset_is_declarative_and_distinct() {
        for (preset, marker) in [
            (PromptPreset::TacticalBar, "▛"),
            (PromptPreset::ShrineRibbon, "「"),
            (PromptPreset::CinematicLine, "╭─"),
            (PromptPreset::PixelFrame, "░▒▓"),
            (PromptPreset::BubblePill, "\u{e0b6}"),
            (PromptPreset::Minimal, "{{ .Path }}"),
        ] {
            let mut t = theme();
            t.overrides
                .as_mut()
                .unwrap()
                .prompt
                .get_or_insert_with(Default::default)
                .preset = Some(preset);
            let config = omp_config(&t);
            assert!(
                omp_is_declarative(&config),
                "{preset:?} must be declarative"
            );
            let text = config.to_string();
            assert!(
                text.contains(marker),
                "{preset:?} expected marker {marker:?} in {text}"
            );
            for block in config["blocks"].as_array().unwrap() {
                for segment in block["segments"].as_array().unwrap() {
                    assert_eq!(segment["style"], "plain");
                }
            }
        }
    }

    #[test]
    fn prompt_preset_snapshots() {
        macro_rules! fixture {
            ($theme:literal, $preset:literal) => {
                (
                    $preset,
                    include_str!(concat!("../../../themes/", $theme, "/manifest.json")),
                    include_str!(concat!("../../../themes/", $theme, "/tokens.json")),
                    include_str!(concat!("../tests/snapshots/", $preset, ".omp.json")),
                )
            };
        }
        for (preset, manifest, tokens, snapshot) in [
            fixture!("nerv-eva", "tactical-bar"),
            fixture!("kyoto-sakura", "shrine-ribbon"),
            fixture!("shinkai-rain", "cinematic-line"),
            fixture!("starlight-8bit", "pixel-frame"),
        ] {
            let pack = ThemePack {
                manifest: serde_json::from_str(manifest).unwrap(),
                tokens: serde_json::from_str(tokens).unwrap(),
            };
            let theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
            let (_, output) = artifacts(&theme, PromptPolicy::ManagedTemplate)
                .into_iter()
                .find(|(path, _)| *path == crate::artifact::names::PROMPT_OMP)
                .unwrap();
            // Snapshots are compared verbatim, but a Windows checkout with
            // `core.autocrlf` can hand us CRLF even for files pinned to LF in
            // `.gitattributes`. Normalise before comparing.
            let snapshot = snapshot.replace("\r\n", "\n");
            assert_eq!(output, snapshot.trim_end(), "{preset}");
        }
    }

    #[test]
    fn policy_controls_which_artifacts_exist() {
        let theme = theme();
        assert!(artifacts(&theme, PromptPolicy::Disabled).is_empty());
        let palette_only = artifacts(&theme, PromptPolicy::PaletteOnly);
        assert_eq!(palette_only.len(), 2);
        assert!(palette_only
            .iter()
            .any(|(path, _)| *path == "starship-palette.toml"));
        assert!(palette_only
            .iter()
            .any(|(path, _)| *path == "prompt.omp.palette.json"));

        let managed = artifacts(&theme, PromptPolicy::ManagedTemplate);
        assert_eq!(managed.len(), 2);
        assert!(managed.iter().any(|(path, _)| *path == "prompt.omp.json"));
    }
}
