//! Declarative prompt toolchain vocabulary and user selection config.
//!
//! All prompt toolchains are strictly built-in Oh My Posh segments and Starship
//! modules (ADR-012: zero `command` segments, zero `[custom.*]` blocks).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::{KisekiError, Result};
use crate::i18n::Lang;

/// Trigger-profile tier of a prompt toolchain segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolchainTier {
    /// Mainstream languages and runtimes (file-triggered, enabled by default).
    Tier1,
    /// Active shell environments (only shown when active, enabled by default).
    Tier2,
    /// Cloud, container, infrastructure, build and package tools (opt-in).
    Tier3,
}

impl ToolchainTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tier1 => "tier1",
            Self::Tier2 => "tier2",
            Self::Tier3 => "tier3",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Tier1 => "T1",
            Self::Tier2 => "T2",
            Self::Tier3 => "T3",
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Tier1, Lang::Zh) => "Tier 1 · 主流语言与运行时（默认开启）",
            (Self::Tier1, Lang::En) => "Tier 1 · Languages & Runtimes (default on)",
            (Self::Tier2, Lang::Zh) => "Tier 2 · 活跃壳环境（默认开启）",
            (Self::Tier2, Lang::En) => "Tier 2 · Active Shell Environments (default on)",
            (Self::Tier3, Lang::Zh) => "Tier 3 · 云 / 容器 / 构建与包管理（按需开启）",
            (Self::Tier3, Lang::En) => "Tier 3 · Cloud, Containers, Build & Pkg (opt-in)",
        }
    }

    pub const fn default_enabled(self) -> bool {
        matches!(self, Self::Tier1 | Self::Tier2)
    }
}

/// Built-in declarative prompt toolchain segments supported by Kiseki.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PromptToolchain {
    // --- Tier 1: Mainstream languages & runtimes (default on) ---
    Rust,
    Bun,
    Deno,
    Node,
    Uv,
    Python,
    Go,
    Java,
    Kotlin,
    Swift,
    Ruby,
    Php,
    Dotnet,
    Elixir,
    Zig,
    Lua,
    Dart,
    Cmake,

    // --- Tier 2: Active shell environments (default on) ---
    NixShell,

    // --- Tier 3: Cloud, containers, infra, build & pkg managers (opt-in) ---
    Docker,
    Kubectl,
    Terraform,
    Aws,
    Gcp,
    Azure,
    Helm,
    Flutter,
    Gradle,
    Maven,
    Npm,
    Pnpm,
    Yarn,
}

impl PromptToolchain {
    /// Complete ordered catalog of all built-in toolchains.
    pub const ALL: &'static [Self] = &[
        // Tier 1
        Self::Rust,
        Self::Bun,
        Self::Deno,
        Self::Node,
        Self::Uv,
        Self::Python,
        Self::Go,
        Self::Java,
        Self::Kotlin,
        Self::Swift,
        Self::Ruby,
        Self::Php,
        Self::Dotnet,
        Self::Elixir,
        Self::Zig,
        Self::Lua,
        Self::Dart,
        Self::Cmake,
        // Tier 2
        Self::NixShell,
        // Tier 3
        Self::Docker,
        Self::Kubectl,
        Self::Terraform,
        Self::Aws,
        Self::Gcp,
        Self::Azure,
        Self::Helm,
        Self::Flutter,
        Self::Gradle,
        Self::Maven,
        Self::Npm,
        Self::Pnpm,
        Self::Yarn,
    ];

    /// Canonical lowercase identifier used in `config.toml` and CLI flags.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Bun => "bun",
            Self::Deno => "deno",
            Self::Node => "node",
            Self::Uv => "uv",
            Self::Python => "python",
            Self::Go => "go",
            Self::Java => "java",
            Self::Kotlin => "kotlin",
            Self::Swift => "swift",
            Self::Ruby => "ruby",
            Self::Php => "php",
            Self::Dotnet => "dotnet",
            Self::Elixir => "elixir",
            Self::Zig => "zig",
            Self::Lua => "lua",
            Self::Dart => "dart",
            Self::Cmake => "cmake",
            Self::NixShell => "nix-shell",
            Self::Docker => "docker",
            Self::Kubectl => "kubectl",
            Self::Terraform => "terraform",
            Self::Aws => "aws",
            Self::Gcp => "gcp",
            Self::Azure => "azure",
            Self::Helm => "helm",
            Self::Flutter => "flutter",
            Self::Gradle => "gradle",
            Self::Maven => "maven",
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
        }
    }

    /// Human-friendly display name.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Bun => "Bun",
            Self::Deno => "Deno",
            Self::Node => "Node.js",
            Self::Uv => "uv",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Swift => "Swift",
            Self::Ruby => "Ruby",
            Self::Php => "PHP",
            Self::Dotnet => ".NET",
            Self::Elixir => "Elixir",
            Self::Zig => "Zig",
            Self::Lua => "Lua",
            Self::Dart => "Dart",
            Self::Cmake => "CMake",
            Self::NixShell => "Nix Shell",
            Self::Docker => "Docker",
            Self::Kubectl => "Kubernetes",
            Self::Terraform => "Terraform",
            Self::Aws => "AWS",
            Self::Gcp => "GCP",
            Self::Azure => "Azure",
            Self::Helm => "Helm",
            Self::Flutter => "Flutter",
            Self::Gradle => "Gradle",
            Self::Maven => "Maven",
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "Yarn",
        }
    }

    /// Nerd Font v3 glyph verified present in Kiseki's official font catalog.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Rust => "\u{e7a8}",
            Self::Bun => "\u{e76f}",
            Self::Deno => "\u{e7c0}",
            Self::Node => "\u{e718}",
            Self::Uv => "\u{f0e7}",
            Self::Python => "\u{e606}",
            Self::Go => "\u{e627}",
            Self::Java => "\u{e738}",
            Self::Kotlin => "\u{e634}",
            Self::Swift => "\u{e755}",
            Self::Ruby => "\u{e791}",
            Self::Php => "\u{e608}",
            Self::Dotnet => "\u{e77f}",
            Self::Elixir => "\u{e62d}",
            Self::Zig => "\u{e6a9}",
            Self::Lua => "\u{e620}",
            Self::Dart => "\u{e64c}",
            Self::Cmake => "\u{e794}",
            Self::NixShell => "\u{f313}",
            Self::Docker => "\u{f308}",
            Self::Kubectl => "\u{f10fe}",
            Self::Terraform => "\u{e69a}",
            Self::Aws => "\u{f0ef}",
            Self::Gcp => "\u{f11f6}",
            Self::Azure => "\u{e754}",
            Self::Helm => "\u{e7fb}",
            Self::Flutter => "\u{e7dd}",
            Self::Gradle => "\u{e660}",
            Self::Maven => "\u{e674}",
            Self::Npm => "\u{e71e}",
            Self::Pnpm => "\u{e865}",
            Self::Yarn => "\u{e6a7}",
        }
    }

    pub const fn tier(self) -> ToolchainTier {
        match self {
            Self::Rust
            | Self::Bun
            | Self::Deno
            | Self::Node
            | Self::Uv
            | Self::Python
            | Self::Go
            | Self::Java
            | Self::Kotlin
            | Self::Swift
            | Self::Ruby
            | Self::Php
            | Self::Dotnet
            | Self::Elixir
            | Self::Zig
            | Self::Lua
            | Self::Dart
            | Self::Cmake => ToolchainTier::Tier1,
            Self::NixShell => ToolchainTier::Tier2,
            Self::Docker
            | Self::Kubectl
            | Self::Terraform
            | Self::Aws
            | Self::Gcp
            | Self::Azure
            | Self::Helm
            | Self::Flutter
            | Self::Gradle
            | Self::Maven
            | Self::Npm
            | Self::Pnpm
            | Self::Yarn => ToolchainTier::Tier3,
        }
    }

    pub const fn default_enabled(self) -> bool {
        self.tier().default_enabled()
    }

    /// Executables probed on `$PATH` to show local installation status in CLI/TUI.
    pub const fn probe_binaries(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["rustc", "cargo"],
            Self::Bun => &["bun"],
            Self::Deno => &["deno"],
            Self::Node => &["node"],
            Self::Uv => &["uv"],
            Self::Python => &["python3", "python"],
            Self::Go => &["go"],
            Self::Java => &["java"],
            Self::Kotlin => &["kotlin", "kotlinc"],
            Self::Swift => &["swift"],
            Self::Ruby => &["ruby"],
            Self::Php => &["php"],
            Self::Dotnet => &["dotnet"],
            Self::Elixir => &["elixir"],
            Self::Zig => &["zig"],
            Self::Lua => &["lua", "luajit"],
            Self::Dart => &["dart"],
            Self::Cmake => &["cmake"],
            Self::NixShell => &["nix", "nix-shell"],
            Self::Docker => &["docker"],
            Self::Kubectl => &["kubectl"],
            Self::Terraform => &["terraform", "tofu"],
            Self::Aws => &["aws"],
            Self::Gcp => &["gcloud"],
            Self::Azure => &["az"],
            Self::Helm => &["helm"],
            Self::Flutter => &["flutter"],
            Self::Gradle => &["gradle"],
            Self::Maven => &["mvn"],
            Self::Npm => &["npm"],
            Self::Pnpm => &["pnpm"],
            Self::Yarn => &["yarn"],
        }
    }

    /// True when Starship has a native built-in module for this toolchain.
    pub const fn supports_starship(self) -> bool {
        !matches!(self, Self::Flutter | Self::Npm | Self::Pnpm | Self::Yarn)
    }

    /// Short trigger/scope description for CLI tables and TUI checklists.
    pub const fn description(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Rust, Lang::Zh) => "Cargo.toml / *.rs",
            (Self::Rust, Lang::En) => "Cargo.toml / *.rs",
            (Self::Bun, Lang::Zh) => "bun.lock / bunfig.toml（自动隐藏 Node）",
            (Self::Bun, Lang::En) => "bun.lock / bunfig.toml (hides Node)",
            (Self::Deno, Lang::Zh) => "deno.json / deno.lock（自动隐藏 Node）",
            (Self::Deno, Lang::En) => "deno.json / deno.lock (hides Node)",
            (Self::Node, Lang::Zh) => "package.json / *.js / *.ts",
            (Self::Node, Lang::En) => "package.json / *.js / *.ts",
            (Self::Uv, Lang::Zh) => "uv.lock（自动接管 Python 展示）",
            (Self::Uv, Lang::En) => "uv.lock (replaces Python badge)",
            (Self::Python, Lang::Zh) => "*.py / pyproject.toml / venv",
            (Self::Python, Lang::En) => "*.py / pyproject.toml / venv",
            (Self::Go, Lang::Zh) => "go.mod / *.go",
            (Self::Go, Lang::En) => "go.mod / *.go",
            (Self::Java, Lang::Zh) => "pom.xml / *.gradle / *.java",
            (Self::Java, Lang::En) => "pom.xml / *.gradle / *.java",
            (Self::Kotlin, Lang::Zh) => "*.kt / *.kts",
            (Self::Kotlin, Lang::En) => "*.kt / *.kts",
            (Self::Swift, Lang::Zh) => "Package.swift / *.swift",
            (Self::Swift, Lang::En) => "Package.swift / *.swift",
            (Self::Ruby, Lang::Zh) => "Gemfile / *.rb",
            (Self::Ruby, Lang::En) => "Gemfile / *.rb",
            (Self::Php, Lang::Zh) => "composer.json / *.php",
            (Self::Php, Lang::En) => "composer.json / *.php",
            (Self::Dotnet, Lang::Zh) => "*.csproj / *.sln / global.json",
            (Self::Dotnet, Lang::En) => "*.csproj / *.sln / global.json",
            (Self::Elixir, Lang::Zh) => "mix.exs / *.ex",
            (Self::Elixir, Lang::En) => "mix.exs / *.ex",
            (Self::Zig, Lang::Zh) => "build.zig / *.zig / *.zon",
            (Self::Zig, Lang::En) => "build.zig / *.zig / *.zon",
            (Self::Lua, Lang::Zh) => "*.lua / *.rockspec",
            (Self::Lua, Lang::En) => "*.lua / *.rockspec",
            (Self::Dart, Lang::Zh) => "pubspec.yaml / *.dart",
            (Self::Dart, Lang::En) => "pubspec.yaml / *.dart",
            (Self::Cmake, Lang::Zh) => "CMakeLists.txt / *.cmake",
            (Self::Cmake, Lang::En) => "CMakeLists.txt / *.cmake",
            (Self::NixShell, Lang::Zh) => "进入 nix-shell / nix develop 时显示",
            (Self::NixShell, Lang::En) => "shown inside nix-shell / nix develop",
            (Self::Docker, Lang::Zh) => "Dockerfile / compose.yml 上下文",
            (Self::Docker, Lang::En) => "Dockerfile / compose.yml context",
            (Self::Kubectl, Lang::Zh) => "当前 Kubernetes context/namespace",
            (Self::Kubectl, Lang::En) => "active Kubernetes context/namespace",
            (Self::Terraform, Lang::Zh) => "*.tf / .terraform 工作区",
            (Self::Terraform, Lang::En) => "*.tf / .terraform workspace",
            (Self::Aws, Lang::Zh) => "当前 AWS profile/region",
            (Self::Aws, Lang::En) => "active AWS profile/region",
            (Self::Gcp, Lang::Zh) => "当前 gcloud 项目",
            (Self::Gcp, Lang::En) => "active gcloud project",
            (Self::Azure, Lang::Zh) => "当前 Azure 订阅",
            (Self::Azure, Lang::En) => "active Azure subscription",
            (Self::Helm, Lang::Zh) => "Chart.yaml / helmfile.yaml",
            (Self::Helm, Lang::En) => "Chart.yaml / helmfile.yaml",
            (Self::Flutter, Lang::Zh) => "Flutter SDK（仅 OMP，自动隐藏 Dart）",
            (Self::Flutter, Lang::En) => "Flutter SDK (OMP only, hides Dart)",
            (Self::Gradle, Lang::Zh) => "*.gradle / *.gradle.kts",
            (Self::Gradle, Lang::En) => "*.gradle / *.gradle.kts",
            (Self::Maven, Lang::Zh) => "pom.xml",
            (Self::Maven, Lang::En) => "pom.xml",
            (Self::Npm, Lang::Zh) => "package-lock.json（仅 OMP）",
            (Self::Npm, Lang::En) => "package-lock.json (OMP only)",
            (Self::Pnpm, Lang::Zh) => "pnpm-lock.yaml（仅 OMP）",
            (Self::Pnpm, Lang::En) => "pnpm-lock.yaml (OMP only)",
            (Self::Yarn, Lang::Zh) => "yarn.lock（仅 OMP）",
            (Self::Yarn, Lang::En) => "yarn.lock (OMP only)",
        }
    }

    /// Relative sort key used when emitting Oh My Posh segments so that
    /// deduplicating providers (`bun`/`deno` before `node`, `uv` before `python`,
    /// `flutter` before `dart`) always evaluate before their fallbacks.
    pub const fn render_order(self) -> u16 {
        match self {
            Self::Rust => 10,
            Self::Bun => 20,
            Self::Deno => 21,
            Self::Node => 22,
            Self::Uv => 30,
            Self::Python => 31,
            Self::Go => 40,
            Self::Java => 50,
            Self::Kotlin => 51,
            Self::Swift => 60,
            Self::Ruby => 70,
            Self::Php => 80,
            Self::Dotnet => 90,
            Self::Elixir => 100,
            Self::Zig => 110,
            Self::Lua => 120,
            Self::Flutter => 129,
            Self::Dart => 130,
            Self::Cmake => 140,
            Self::NixShell => 200,
            Self::Docker => 300,
            Self::Kubectl => 310,
            Self::Terraform => 320,
            Self::Aws => 330,
            Self::Gcp => 340,
            Self::Azure => 350,
            Self::Helm => 360,
            Self::Gradle => 370,
            Self::Maven => 380,
            Self::Npm => 390,
            Self::Pnpm => 391,
            Self::Yarn => 392,
        }
    }

    /// Expands a single toolchain ID or group shorthand (`@tier1`, `@tier2`,
    /// `@tier3`, `@all`, `@default`, `@cloud`, `@infra`, `@build`, `@pkg`,
    /// `@js`, `@py`) into canonical toolchains.
    pub fn expand_token(raw: &str) -> Result<Vec<Self>> {
        let normalized = raw.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "@all" | "all" => Ok(Self::ALL.to_vec()),
            "@default" | "default" => Ok(Self::ALL
                .iter()
                .copied()
                .filter(|tc| tc.default_enabled())
                .collect()),
            "@tier1" | "@t1" | "@lang" | "@langs" | "tier1" | "t1" => Ok(Self::ALL
                .iter()
                .copied()
                .filter(|tc| tc.tier() == ToolchainTier::Tier1)
                .collect()),
            "@tier2" | "@t2" | "@env" | "tier2" | "t2" => Ok(Self::ALL
                .iter()
                .copied()
                .filter(|tc| tc.tier() == ToolchainTier::Tier2)
                .collect()),
            "@tier3" | "@t3" | "tier3" | "t3" => Ok(Self::ALL
                .iter()
                .copied()
                .filter(|tc| tc.tier() == ToolchainTier::Tier3)
                .collect()),
            "@js" => Ok(vec![Self::Bun, Self::Deno, Self::Node]),
            "@py" | "@python" => Ok(vec![Self::Uv, Self::Python]),
            "@cloud" => Ok(vec![Self::Aws, Self::Gcp, Self::Azure]),
            "@infra" => Ok(vec![
                Self::Docker,
                Self::Kubectl,
                Self::Terraform,
                Self::Helm,
            ]),
            "@build" => Ok(vec![Self::Cmake, Self::Gradle, Self::Maven, Self::Flutter]),
            "@pkg" => Ok(vec![Self::Npm, Self::Pnpm, Self::Yarn]),
            _ => Ok(vec![normalized.parse()?]),
        }
    }
}

impl std::fmt::Display for PromptToolchain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for PromptToolchain {
    type Err = KisekiError;

    fn from_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" | "cargo" => Ok(Self::Rust),
            "bun" => Ok(Self::Bun),
            "deno" => Ok(Self::Deno),
            "node" | "nodejs" | "js" | "ts" => Ok(Self::Node),
            "uv" => Ok(Self::Uv),
            "python" | "py" => Ok(Self::Python),
            "go" | "golang" => Ok(Self::Go),
            "java" | "jdk" => Ok(Self::Java),
            "kotlin" | "kt" => Ok(Self::Kotlin),
            "swift" => Ok(Self::Swift),
            "ruby" | "rb" => Ok(Self::Ruby),
            "php" => Ok(Self::Php),
            "dotnet" | ".net" | "csharp" | "cs" => Ok(Self::Dotnet),
            "elixir" | "ex" => Ok(Self::Elixir),
            "zig" => Ok(Self::Zig),
            "lua" => Ok(Self::Lua),
            "dart" => Ok(Self::Dart),
            "cmake" => Ok(Self::Cmake),
            "nix-shell" | "nix_shell" | "nix" => Ok(Self::NixShell),
            "docker" | "docker-context" | "docker_context" => Ok(Self::Docker),
            "kubectl" | "kubernetes" | "k8s" | "kube" => Ok(Self::Kubectl),
            "terraform" | "tf" | "tofu" => Ok(Self::Terraform),
            "aws" => Ok(Self::Aws),
            "gcp" | "gcloud" => Ok(Self::Gcp),
            "azure" | "az" => Ok(Self::Azure),
            "helm" => Ok(Self::Helm),
            "flutter" => Ok(Self::Flutter),
            "gradle" => Ok(Self::Gradle),
            "maven" | "mvn" => Ok(Self::Maven),
            "npm" => Ok(Self::Npm),
            "pnpm" => Ok(Self::Pnpm),
            "yarn" => Ok(Self::Yarn),
            other => Err(KisekiError::other(format!(
                "unknown prompt toolchain {other:?}; run `kiseki prompt list` to see available IDs and @groups"
            ))),
        }
    }
}

/// Base selection preset for prompt toolchains (`[prompt]` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PromptToolchainPreset {
    /// Tier 1 languages/runtimes + Tier 2 active shell environments.
    #[default]
    Default,
    /// All built-in toolchains (Tier 1 + Tier 2 + Tier 3).
    All,
    /// No toolchains enabled by base preset (use `enable` for an explicit list).
    None,
}

impl PromptToolchainPreset {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::All => "all",
            Self::None => "none",
        }
    }

    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Default)
    }

    pub const fn includes(self, tc: PromptToolchain) -> bool {
        match self {
            Self::Default => tc.default_enabled(),
            Self::All => true,
            Self::None => false,
        }
    }
}

/// User-level prompt toolchain selection persisted under `[prompt]` in `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PromptToolchainConfig {
    /// Base set (`default` = Tier 1 + Tier 2, `all` = Tier 1 + 2 + 3, `none` = empty).
    #[serde(default, skip_serializing_if = "PromptToolchainPreset::is_default")]
    pub preset: PromptToolchainPreset,
    /// Toolchains explicitly enabled on top of `preset`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enable: Vec<PromptToolchain>,
    /// Toolchains explicitly suppressed from `preset`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disable: Vec<PromptToolchain>,
}

impl PromptToolchainConfig {
    /// True when the configuration is completely at built-in defaults.
    pub fn is_default(&self) -> bool {
        self.preset.is_default() && self.enable.is_empty() && self.disable.is_empty()
    }

    /// True when `tc` is enabled under this configuration.
    pub fn is_enabled(&self, tc: PromptToolchain) -> bool {
        if self.disable.contains(&tc) {
            return false;
        }
        if self.enable.contains(&tc) {
            return true;
        }
        self.preset.includes(tc)
    }

    /// Resolves enabled toolchains in canonical catalog order (`Tier1 -> Tier2 -> Tier3`).
    pub fn resolve(&self) -> Vec<PromptToolchain> {
        PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|&tc| self.is_enabled(tc))
            .collect()
    }

    /// Resolves enabled toolchains in deterministic prompt rendering order so
    /// deduplicating providers (`bun`/`deno` before `node`, `uv` before `python`,
    /// `flutter` before `dart`) always evaluate before their fallbacks.
    pub fn resolve_render_order(&self) -> Vec<PromptToolchain> {
        let mut out = self.resolve();
        out.sort_by_key(|tc| tc.render_order());
        out
    }

    /// Enables each item in `items`, preserving minimal delta against `self.preset`.
    pub fn enable_all(&mut self, items: &[PromptToolchain]) {
        for &tc in items {
            self.disable.retain(|&x| x != tc);
            if !self.preset.includes(tc) && !self.enable.contains(&tc) {
                self.enable.push(tc);
            }
        }
        self.normalize();
    }

    /// Disables each item in `items`, preserving minimal delta against `self.preset`.
    pub fn disable_all(&mut self, items: &[PromptToolchain]) {
        for &tc in items {
            self.enable.retain(|&x| x != tc);
            if self.preset.includes(tc) && !self.disable.contains(&tc) {
                self.disable.push(tc);
            }
        }
        self.normalize();
    }

    /// Replaces the configuration with an exact selected set, choosing the
    /// cleanest representation (`default` / `all` / `none` / minimal delta).
    pub fn set_from_selection(&mut self, selected: &[PromptToolchain]) {
        let wanted: BTreeSet<PromptToolchain> = selected.iter().copied().collect();
        let all_set: BTreeSet<PromptToolchain> = PromptToolchain::ALL.iter().copied().collect();
        let default_set: BTreeSet<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| tc.default_enabled())
            .collect();

        if wanted == default_set {
            *self = Self::default();
            return;
        }
        if wanted == all_set {
            *self = Self {
                preset: PromptToolchainPreset::All,
                enable: Vec::new(),
                disable: Vec::new(),
            };
            return;
        }
        if wanted.is_empty() {
            *self = Self {
                preset: PromptToolchainPreset::None,
                enable: Vec::new(),
                disable: Vec::new(),
            };
            return;
        }

        // Compare delta size against `default` vs explicit `none` list and pick
        // whichever is cleaner for `config.toml`.
        let default_enable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| wanted.contains(tc) && !default_set.contains(tc))
            .collect();
        let default_disable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| default_set.contains(tc) && !wanted.contains(tc))
            .collect();
        let default_delta = default_enable.len() + default_disable.len();

        let all_disable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| !wanted.contains(tc))
            .collect();

        let none_enable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| wanted.contains(tc))
            .collect();

        if default_delta <= none_enable.len() && default_delta <= all_disable.len() {
            *self = Self {
                preset: PromptToolchainPreset::Default,
                enable: default_enable,
                disable: default_disable,
            };
        } else if all_disable.len() < none_enable.len() {
            *self = Self {
                preset: PromptToolchainPreset::All,
                enable: Vec::new(),
                disable: all_disable,
            };
        } else {
            *self = Self {
                preset: PromptToolchainPreset::None,
                enable: none_enable,
                disable: Vec::new(),
            };
        }
    }

    /// Resets back to built-in defaults (Tier 1 + Tier 2).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Concise bilingual summary suitable for `kiseki status` and `kiseki prompt status`.
    pub fn summary(&self, lang: Lang) -> String {
        let resolved = self.resolve();
        let total = resolved.len();
        if self.is_default() {
            return match lang {
                Lang::Zh => format!("默认（{total} 项：Tier 1 语言/运行时 + Tier 2 壳环境）"),
                Lang::En => format!("default ({total}: Tier 1 languages/runtimes + Tier 2 envs)"),
            };
        }
        if self.preset == PromptToolchainPreset::All && self.disable.is_empty() {
            return match lang {
                Lang::Zh => format!("全部开启（{total} 项：Tier 1 + 2 + 3）"),
                Lang::En => format!("all enabled ({total}: Tier 1 + 2 + 3)"),
            };
        }
        if total == 0 {
            return match lang {
                Lang::Zh => "已全部关闭（0 项）".to_string(),
                Lang::En => "none (0 enabled)".to_string(),
            };
        }
        let mut notes = Vec::new();
        if !self.enable.is_empty() {
            let names: Vec<&str> = self.enable.iter().map(|tc| tc.as_str()).collect();
            notes.push(format!("+{}", names.join(", ")));
        }
        if !self.disable.is_empty() {
            let names: Vec<&str> = self.disable.iter().map(|tc| tc.as_str()).collect();
            notes.push(format!("-{}", names.join(", ")));
        }
        match lang {
            Lang::Zh => {
                if notes.is_empty() {
                    format!("自定义（{total} 项）")
                } else {
                    format!("自定义（{total} 项：{}）", notes.join(" "))
                }
            }
            Lang::En => {
                if notes.is_empty() {
                    format!("custom ({total} enabled)")
                } else {
                    format!("custom ({total} enabled: {})", notes.join(" "))
                }
            }
        }
    }

    fn normalize(&mut self) {
        let mut enable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| self.enable.contains(tc) && !self.preset.includes(*tc))
            .collect();
        let mut disable: Vec<PromptToolchain> = PromptToolchain::ALL
            .iter()
            .copied()
            .filter(|tc| self.disable.contains(tc) && self.preset.includes(*tc))
            .collect();
        enable.dedup();
        disable.dedup();
        self.enable = enable;
        self.disable = disable;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_enables_tier1_and_tier2_only() {
        let cfg = PromptToolchainConfig::default();
        assert!(cfg.is_default());
        let resolved = cfg.resolve();
        assert!(resolved.contains(&PromptToolchain::Rust));
        assert!(resolved.contains(&PromptToolchain::Bun));
        assert!(resolved.contains(&PromptToolchain::Deno));
        assert!(resolved.contains(&PromptToolchain::Node));
        assert!(resolved.contains(&PromptToolchain::Uv));
        assert!(resolved.contains(&PromptToolchain::Python));
        assert!(resolved.contains(&PromptToolchain::NixShell));
        assert!(!resolved.contains(&PromptToolchain::Docker));
        assert!(!resolved.contains(&PromptToolchain::Kubectl));
        assert!(!resolved.contains(&PromptToolchain::Azure));
        assert_eq!(resolved.len(), 19);
    }

    #[test]
    fn render_order_places_dedup_providers_before_fallbacks() {
        let cfg = PromptToolchainConfig {
            preset: PromptToolchainPreset::All,
            ..Default::default()
        };
        let order = cfg.resolve_render_order();
        let pos = |tc: PromptToolchain| order.iter().position(|&x| x == tc).unwrap();
        assert!(pos(PromptToolchain::Bun) < pos(PromptToolchain::Node));
        assert!(pos(PromptToolchain::Deno) < pos(PromptToolchain::Node));
        assert!(pos(PromptToolchain::Uv) < pos(PromptToolchain::Python));
        assert!(pos(PromptToolchain::Flutter) < pos(PromptToolchain::Dart));
    }

    #[test]
    fn parse_aliases_and_groups() {
        assert_eq!(
            "golang".parse::<PromptToolchain>().unwrap(),
            PromptToolchain::Go
        );
        assert_eq!(
            "k8s".parse::<PromptToolchain>().unwrap(),
            PromptToolchain::Kubectl
        );
        assert_eq!(
            "az".parse::<PromptToolchain>().unwrap(),
            PromptToolchain::Azure
        );
        assert_eq!(
            "mvn".parse::<PromptToolchain>().unwrap(),
            PromptToolchain::Maven
        );
        assert_eq!(
            PromptToolchain::expand_token("@cloud").unwrap(),
            vec![
                PromptToolchain::Aws,
                PromptToolchain::Gcp,
                PromptToolchain::Azure
            ]
        );
        assert_eq!(PromptToolchain::expand_token("@tier3").unwrap().len(), 13);
        assert!("bogus".parse::<PromptToolchain>().is_err());
    }

    #[test]
    fn delta_enable_disable_and_selection_roundtrip() {
        let mut cfg = PromptToolchainConfig::default();
        cfg.enable_all(&[PromptToolchain::Docker, PromptToolchain::Kubectl]);
        assert!(cfg.is_enabled(PromptToolchain::Docker));
        assert_eq!(
            cfg.enable,
            vec![PromptToolchain::Docker, PromptToolchain::Kubectl]
        );

        cfg.disable_all(&[PromptToolchain::Docker, PromptToolchain::Php]);
        assert!(!cfg.is_enabled(PromptToolchain::Docker));
        assert!(!cfg.is_enabled(PromptToolchain::Php));
        assert_eq!(cfg.enable, vec![PromptToolchain::Kubectl]);
        assert_eq!(cfg.disable, vec![PromptToolchain::Php]);

        cfg.set_from_selection(&[PromptToolchain::Rust, PromptToolchain::Bun]);
        assert_eq!(cfg.preset, PromptToolchainPreset::None);
        assert_eq!(
            cfg.enable,
            vec![PromptToolchain::Rust, PromptToolchain::Bun]
        );

        cfg.reset();
        assert!(cfg.is_default());
    }
}
